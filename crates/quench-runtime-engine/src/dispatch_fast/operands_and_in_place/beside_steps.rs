//! Staged value steps (`GetField`, `SetField`, `GetIndex`, `SetIndex`, `Binary`, `Unary`) run
//! beside frameless activations through `unwound_in_place` without materializing frames.

use super::super::return_value_general_in_lane;
use super::*;
use quench_runtime::bytecode::{FieldBase, FieldLookup, ImmediateRole, ValueStep};
use quench_runtime::staged::meaning_facts::is_get_field_operation;
use quench_runtime::staged::meaning_fast::{ElementAccess, element_access, set_field_store};
use quench_runtime::staged::{DecodeContext, Operation};

/// Executes `instruction` at `ip` beside frameless activations where its semantics match an
/// in-place VM helper, unwinding in lane on errors instead of materializing frames.
pub(super) fn step_beside_in_lane(
    cx: *mut LaneContext,
    code: &ResidualProgram,
    ip: Ip,
    instruction: WideInstruction,
) -> Option<Resumed> {
    let flags = instruction.result_flags();
    if flags != 0 && flags != RETURN_REGISTER {
        return None;
    }
    let returns = flags == RETURN_REGISTER;
    let plain = instruction.without_return();
    if let Some(resumed) = beside_value_op(cx, ip, plain, returns) {
        return Some(resumed);
    }
    let decoded = Operation::<(), ()>::decode(plain, DecodeContext::of(code))?;
    beside_decoded_op(cx, ip, plain, returns, &decoded)
}

fn beside_decoded_op(
    cx: *mut LaneContext,
    ip: Ip,
    plain: WideInstruction,
    returns: bool,
    decoded: &Operation<(), ()>,
) -> Option<Resumed> {
    beside_field_read(cx, ip, plain, returns, decoded)
        .or_else(|| beside_element(cx, ip, plain, returns, decoded))
        .or_else(|| beside_field_write(cx, ip, plain, returns, decoded))
}

fn beside_field_base(r: Registers, base: FieldBase) -> Option<Value> {
    if base == FieldBase::THIS {
        let this = r.this();
        (!this.is_deleted()).then_some(this)
    } else {
        base.register_index().map(|reg| r.get(reg))
    }
}

fn beside_field_read(
    cx: *mut LaneContext,
    ip: Ip,
    plain: WideInstruction,
    returns: bool,
    decoded: &Operation<(), ()>,
) -> Option<Resumed> {
    if !is_get_field_operation(Some(decoded))
        || plain.op().immediate_role() != ImmediateRole::FieldLookup
    {
        return None;
    }
    let Some(FieldLookup::Atom {
        atom,
        base,
        cache_site,
    }) = plain.field_lookup()
    else {
        return None;
    };
    let r = unsafe { (*cx).registers };
    let object = beside_field_base(r, base)?;
    match unwound_in_place(cx, ip, |vm, code| {
        vm.get_field_cached(code, object, atom, cache_site)
    }) {
        Ok(val) => Some(finish_beside_value(
            cx,
            ip,
            plain,
            returns,
            plain.result_register(),
            val,
        )),
        Err(next) => Some(Resumed::Exit(next)),
    }
}

fn beside_element(
    cx: *mut LaneContext,
    ip: Ip,
    plain: WideInstruction,
    returns: bool,
    decoded: &Operation<(), ()>,
) -> Option<Resumed> {
    match element_access(*decoded)? {
        ElementAccess::Write {
            value,
            base,
            key,
            strict,
        } if !returns => Some(beside_element_write(cx, ip, plain, (value, base, key, strict))),
        ElementAccess::Read {
            base,
            key,
            destination,
        } => beside_element_read(cx, ip, plain, returns, (base, key.0, destination)),
        _ => None,
    }
}

fn beside_element_write(
    cx: *mut LaneContext,
    ip: Ip,
    plain: WideInstruction,
    (value, base, key, strict): (
        quench_runtime::bytecode::Register,
        quench_runtime::bytecode::Register,
        quench_runtime::bytecode::Register,
        bool,
    ),
) -> Resumed {
    let r = unsafe { (*cx).registers };
    let (object, key_val, val) = (r.get(base), r.get(key), r.get(value));
    match unwound_in_place(cx, ip, |vm, code| {
        vm.set_index_mode(code, object, key_val, val, strict)
    }) {
        Ok(()) => resume_beside_next(cx, ip, plain),
        Err(next) => Resumed::Exit(next),
    }
}

fn beside_element_read(
    cx: *mut LaneContext,
    ip: Ip,
    plain: WideInstruction,
    returns: bool,
    (base, key, destination): (
        quench_runtime::bytecode::Register,
        u16,
        quench_runtime::bytecode::Register,
    ),
) -> Option<Resumed> {
    let r = unsafe { (*cx).registers };
    let object = r.get(base);
    let key_val = operand_value_in_lane(cx, r, key)?;
    match unwound_in_place(cx, ip, |vm, code| vm.get_index(code, object, key_val)) {
        Ok(val) => Some(finish_beside_value(
            cx,
            ip,
            plain,
            returns,
            destination,
            val,
        )),
        Err(next) => Some(Resumed::Exit(next)),
    }
}

fn beside_field_write(
    cx: *mut LaneContext,
    ip: Ip,
    plain: WideInstruction,
    returns: bool,
    decoded: &Operation<(), ()>,
) -> Option<Resumed> {
    if returns {
        return None;
    }
    let (value_reg, object_reg, atom, site, strict) = set_field_store(Some(decoded))?;
    let r = unsafe { (*cx).registers };
    let base = object_reg.map_or(FieldBase::THIS, |reg| FieldBase(u16::from(reg)));
    let receiver = beside_field_base(r, base)?;
    let val = r.get(value_reg);
    match unwound_in_place(cx, ip, |vm, code| {
        vm.set_field_cached(code, receiver, atom, val, site, strict)
    }) {
        Ok(()) => Some(resume_beside_next(cx, ip, plain)),
        Err(next) => Some(Resumed::Exit(next)),
    }
}

fn beside_value_op(
    cx: *mut LaneContext,
    ip: Ip,
    plain: WideInstruction,
    returns: bool,
) -> Option<Resumed> {
    match plain.op().value_step()? {
        ValueStep::Binary => beside_binary(cx, ip, plain, returns),
        ValueStep::Unary => Some(beside_unary(cx, ip, plain, returns)),
        ValueStep::CompareJump => None,
    }
}

fn beside_binary(
    cx: *mut LaneContext,
    ip: Ip,
    plain: WideInstruction,
    returns: bool,
) -> Option<Resumed> {
    let r = unsafe { (*cx).registers };
    let left = operand_value_in_lane(cx, r, plain.operand_b().0)?;
    let right = operand_value_in_lane(cx, r, plain.operand_c().0)?;
    let op = plain.binary_operator();
    match unwound_in_place(cx, ip, |vm, code| vm.binary(code, op, left, right)) {
        Ok(val) => Some(finish_beside_value(
            cx,
            ip,
            plain,
            returns,
            plain.result_register(),
            val,
        )),
        Err(next) => Some(Resumed::Exit(next)),
    }
}

fn beside_unary(
    cx: *mut LaneContext,
    ip: Ip,
    plain: WideInstruction,
    returns: bool,
) -> Resumed {
    let r = unsafe { (*cx).registers };
    let val = r.get(plain.register_b());
    let op = plain.unary_operator();
    match unwound_in_place(cx, ip, |vm, code| vm.unary(code, op, val)) {
        Ok(val) => finish_beside_value(cx, ip, plain, returns, plain.result_register(), val),
        Err(next) => Resumed::Exit(next),
    }
}

fn finish_beside_value(
    cx: *mut LaneContext,
    ip: Ip,
    plain: WideInstruction,
    returns: bool,
    dst: quench_runtime::bytecode::Register,
    value: Value,
) -> Resumed {
    if returns {
        // SAFETY: `cx` points to the active `LaneContext`, whose `vm` outlives every lane call.
        unsafe { vm(cx) }.reset_extra_returns_if_set();
        return return_value_general_in_lane(cx, ip, value);
    }
    let r = unsafe { (*cx).registers };
    r.set(dst, value);
    resume_beside_next(cx, ip, plain)
}

fn resume_beside_next(cx: *mut LaneContext, ip: Ip, plain: WideInstruction) -> Resumed {
    let r = unsafe { (*cx).registers };
    let memory = memory_after_step(cx, unsafe { (*cx).memory });
    Resumed::At(
        r,
        following(ip),
        Carried {
            memory,
            ..Carried::stepped(cx, Carried::script(cx), r, plain)
        },
    )
}
