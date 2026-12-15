//! `Binary`, `Unary` and comparison-jump steps of an activation with no frame of its own (a native callee, a lane
//! callee): made over the values the records name in the registers and the program's constants, as `Vm::step` makes
//! them in a frame, so the activations stay the lane's unless guest code the step ran made them frames.
use super::body_calls::left_at;
use super::vm_steps::raised_step_status;
use super::*;
use crate::compiled::{LANE_CALL_BRANCHED, LANE_CALL_COMPLETED, LANE_CALL_MISSED};
use quench_runtime::bytecode::ValueStep;
use quench_runtime::staged::meaning_fast::{ElementAccess, element_access};
use quench_runtime::staged::{DecodeContext, Operation, Sloppy, Strict, Strictness};

/// A value step's operands: left and right (a unary step's is its operand twice).
const OPERANDS: usize = 2;

/// What the value step made: the value it writes to its result register, and whether it takes its jump.
struct Made {
    value: Option<Value>,
    jumps: bool,
}

/// The operand values of the value step `instruction`, read from the registers `r` and the program's constants; `None`
/// for an operand of another kind (a local, which only a frame holds).
fn operand_values(
    cx: *mut LaneContext,
    r: Registers,
    step: ValueStep,
    instruction: WideInstruction,
) -> Option<[Value; OPERANDS]> {
    match step {
        ValueStep::Unary => Some([r.get(instruction.register_b()); OPERANDS]),
        ValueStep::Binary | ValueStep::CompareJump => Some([
            operand_value_in_lane(cx, r, instruction.operand_b().0)?,
            operand_value_in_lane(cx, r, instruction.operand_c().0)?,
        ]),
    }
}

/// An operation the interpreter can complete without allocating, raising or calling
/// guest code. Only commit the result once the operator has answered. Any refusal
/// leaves the registers untouched for the full step.
///
/// # Safety
/// `cx` is the running lane's context and `call_pc` names the step in its active body.
pub(super) unsafe fn decided_step(cx: *mut LaneContext, call_pc: u64) -> Option<u64> {
    // A frameless leaf still has its caller on top. The full step materializes it
    // before looking up the instruction in the leaf's own body.
    if !unsafe { (*cx).leaf.call }.is_null() {
        return None;
    }
    let body = running_body_in_lane(cx);
    let instruction = body.widened(*body.code.get(call_pc as usize)?);
    let step = instruction.op().value_step()?;
    if instruction.result_flags() != 0 || matches!(step, ValueStep::Unary) {
        return None;
    }
    // SAFETY: a native callee can own a different window than the lane context.
    let r = unsafe { operand_registers(cx, instruction) }?;
    let [left, right] = operand_values(cx, r, step, instruction)?;
    decided_outcome(unsafe { vm(cx) }, step, instruction, r, left, right)
}

/// The outcome of a decided value step over `left` and `right`: a binary result is written to its
/// register once the operator answered, a comparison's branch is taken where it holds.
fn decided_outcome(
    vm: &mut Vm,
    step: ValueStep,
    instruction: WideInstruction,
    r: Registers,
    left: Value,
    right: Value,
) -> Option<u64> {
    match step {
        ValueStep::Binary => {
            let destination = instruction.defined_register()?;
            let value = vm.number_binary(instruction.binary_operator(), left, right)?;
            r.set(destination, value);
            Some(LANE_CALL_COMPLETED)
        }
        ValueStep::CompareJump => {
            let holds =
                vm.relation_without_guest(instruction.binary_operator_field(), left, right)?;
            Some(if holds {
                LANE_CALL_COMPLETED
            } else {
                LANE_CALL_BRANCHED
            })
        }
        ValueStep::Unary => None,
    }
}

/// The registers a binary operation reads its operands from: the running native callee's frame when one is
/// on top of the lane (`None` where a local operand is among them, which the context's environment would
/// answer), else the context's registers.
///
/// # Safety
/// `cx` is the running lane's context.
unsafe fn operand_registers(
    cx: *mut LaneContext,
    instruction: WideInstruction,
) -> Option<Registers> {
    let stack = &unsafe { vm(cx) }.lane_stack;
    if stack.top_is_native() || stack.top_native().is_some() {
        let local = |encoded: u16| {
            quench_runtime::bytecode::Operand(encoded).kind()
                == Some(quench_runtime::bytecode::OperandKind::Local)
        };
        if local(instruction.operand_b().0) || local(instruction.operand_c().0) {
            return None;
        }
        Some(Registers(stack.top_frame()?.window_ptr()))
    } else {
        Some(unsafe { (*cx).registers })
    }
}

/// The step `instruction` of its operand values `[left, right]`.
fn make(
    vm: &mut Vm,
    code: &ResidualProgram,
    (step, instruction): (ValueStep, WideInstruction),
    [left, right]: [Value; 2],
) -> Result<Made, JsError> {
    Ok(match step {
        ValueStep::Binary => Made {
            value: Some(vm.binary(code, instruction.binary_operator(), left, right)?),
            jumps: false,
        },
        ValueStep::Unary => Made {
            value: Some(vm.unary(code, instruction.unary_operator(), left)?),
            jumps: false,
        },
        ValueStep::CompareJump => Made {
            value: None,
            jumps: !vm.binary_truthy(code, instruction.binary_operator_field(), left, right)?,
        },
    })
}

/// The record at `call_pc` of the innermost activation, where it is a value step (a `Binary`, a `Unary` or a comparison
/// jump that defines no local): `LANE_CALL_COMPLETED` with the result written, `LANE_CALL_BRANCHED` where the jump is
/// taken, `LANE_CALL_LEFT` where guest code the step ran made the activations frames, which resume after it,
/// `LANE_CALL_MISSED` where an operand is no register or constant, `raised_step_status` where the step raised (the
/// error stashed for the general path); `None` for any other record. A returning record is made as the step that writes its result register: the
/// body's own `Return` row completes the activation with it.
///
/// # Safety
/// As `body_general_step`; `record` is the record at `call_pc`.
pub(super) unsafe fn activation_value_step(
    cx: *mut LaneContext,
    call_pc: u64,
    record: WideInstruction,
) -> Option<u64> {
    let instruction = record.without_return();
    // The opcode catalog already identifies arithmetic and comparison steps.
    // They cannot be field, element or literal operations. A flagged step still
    // needs the general path to complete its result.
    if let Some(step) = instruction.op().value_step() {
        return (instruction.result_flags() == 0)
            .then(|| unsafe { value_step_in_lane(cx, call_pc, instruction, step) });
    }
    if let Some(status) = unsafe { activation_field_read(cx, call_pc, instruction) } {
        return Some(status);
    }
    if let Some(status) = unsafe { activation_field_write(cx, call_pc, instruction) } {
        return Some(status);
    }
    if let Some(status) = unsafe { activation_element_step(cx, call_pc, instruction) } {
        return Some(status);
    }
    let effect = crate::compiled::lane_words::ArrayEffect::decode(instruction)?;
    Some(unsafe { activation_literal_step(cx, effect) })
}

/// The value step `instruction` of `step` at `call_pc` of the innermost activation makes over the registers and the
/// program's constants, as `activation_value_step` answers it.
///
/// # Safety
/// As `activation_value_step`.
unsafe fn value_step_in_lane(
    cx: *mut LaneContext,
    call_pc: u64,
    instruction: WideInstruction,
    step: ValueStep,
) -> u64 {
    let r = unsafe { (*cx).registers };
    let Some(values) = operand_values(cx, r, step, instruction) else {
        return LANE_CALL_MISSED;
    };
    let ip = unsafe { (*cx).base.add(call_pc as usize) };
    let Some(made) = in_place_in_lane(cx, ip, |vm, code| {
        make(vm, code, (step, instruction), values)
    }) else {
        return raised_step_status(cx, r, ip);
    };
    // Guest code the step ran may have made the activations frames, whose registers these are.
    let after = unsafe { (*cx).registers };
    if let Some(value) = made.value {
        after.set(instruction.result_register(), value);
    }
    if after.0 == r.0 {
        return if made.jumps {
            LANE_CALL_BRANCHED
        } else {
            LANE_CALL_COMPLETED
        };
    }
    let resume = if made.jumps {
        unsafe { (*cx).base.add(instruction.jump_target() as usize) }
    } else {
        following(ip)
    };
    left_at(cx, resume, made.value.unwrap_or(Value::UNDEFINED))
}

/// `LANE_CALL_COMPLETED` where the step an activation ran left its registers in place, else `LANE_CALL_LEFT` with the
/// activations left at the record after `ip` holding `written`, as guest code the step ran made them frames.
///
/// # Safety
/// `cx` is the running lane's context and `r` its registers, as the step read them.
unsafe fn settle_step(cx: *mut LaneContext, ip: Ip, r: Registers, written: Value) -> u64 {
    if unsafe { (*cx).registers }.0 == r.0 {
        return LANE_CALL_COMPLETED;
    }
    left_at(cx, following(ip), written)
}

/// The object a named field read off `base` reads over the registers `r`: `this`, or the register `base` names; `None`
/// for a receiver that is no object (a primitive's read is the frame step's).
///
/// # Safety
/// `cx` is the running lane's context.
unsafe fn field_read_receiver(
    cx: *mut LaneContext,
    r: Registers,
    base: quench_runtime::bytecode::FieldBase,
) -> Option<Value> {
    let object = if base == quench_runtime::bytecode::FieldBase::THIS {
        r.this()
    } else {
        r.get(base.register_index()?)
    };
    if !unsafe { vm(cx) }.is_object_like(object) {
        return None;
    }
    Some(object)
}

/// The named field read `instruction` at `call_pc` of the innermost activation (`GetField` of one atom off a register
/// or the receiver, writing its result register alone), made by the interpreter's own cached read
/// (`Vm::get_field_cached`) over the activation's registers: `LANE_CALL_COMPLETED` with the result written,
/// `LANE_CALL_LEFT` where a getter it ran made the activations frames, `raised_step_status` where it raised; `None` for
/// any other record, or a receiver that is no object (a primitive's read is the frame step's).
///
/// # Safety
/// As `activation_value_step`.
unsafe fn activation_field_read(
    cx: *mut LaneContext,
    call_pc: u64,
    instruction: WideInstruction,
) -> Option<u64> {
    // A decode declines a record with result flags, so a flagged record (a return or a `this` write) reads as none.
    let Some((
        quench_runtime::bytecode::FieldLookup::Atom {
            atom,
            base,
            cache_site,
        },
        destination,
    )) = quench_runtime::staged::meaning_facts::read_field_parts(
        quench_runtime::staged::meaning::decoded(instruction).as_ref(),
    )
    else {
        return None;
    };
    let r = unsafe { (*cx).registers };
    let object = unsafe { field_read_receiver(cx, r, base) }?;
    let ip = unsafe { (*cx).base.add(call_pc as usize) };
    let Some(value) = in_place_in_lane(cx, ip, |vm, code| {
        vm.get_field_cached(code, object, atom, cache_site)
    }) else {
        return Some(raised_step_status(cx, r, ip));
    };
    unsafe { (*cx).registers }.set(destination, value);
    Some(unsafe { settle_step(cx, ip, r, value) })
}

/// The cached store `object.atom = value` of the record at `call_pc` of the innermost activation over the registers `r`
/// (`Vm::set_field_cached`), an add or a setter included: `LANE_CALL_COMPLETED`, `LANE_CALL_LEFT` where a setter it ran
/// made the activations frames, `raised_step_status` where it raised; `None` for a receiver that is no object (a
/// primitive's store, an unbound `this`, is the frame step's).
///
/// # Safety
/// As `activation_value_step`.
unsafe fn set_field_in_lane<S: Strictness>(
    cx: *mut LaneContext,
    call_pc: u64,
    r: Registers,
    object: Option<quench_runtime::bytecode::Register>,
    value: quench_runtime::bytecode::Register,
    (atom, site): (Atom, u16),
) -> Option<u64> {
    let receiver = match object {
        Some(register) => r.get(register),
        None => r.this(),
    };
    if !unsafe { vm(cx) }.is_object_like(receiver) {
        return None;
    }
    let value = r.get(value);
    let ip = unsafe { (*cx).base.add(call_pc as usize) };
    if in_place_in_lane(cx, ip, |vm, code| {
        vm.set_field_cached::<S>(code, receiver, atom, value, site)
    })
    .is_none()
    {
        return Some(raised_step_status(cx, r, ip));
    }
    Some(unsafe { settle_step(cx, ip, r, Value::UNDEFINED) })
}

/// The named field store `instruction` at `call_pc` of the innermost activation (`SetField` off a register or
/// `SetThisField`, the staged field store row), made by the interpreter's own cached store (`Vm::set_field_cached`) over the
/// activation's registers, an add or a setter included: `LANE_CALL_COMPLETED`, `LANE_CALL_LEFT` where a setter it ran
/// made the activations frames, `raised_step_status` where it raised; `None` for any other record, or a receiver that is
/// no object (a primitive's store, an unbound `this`, is the frame step's).
///
/// # Safety
/// As `activation_value_step`.
unsafe fn activation_field_write(
    cx: *mut LaneContext,
    call_pc: u64,
    instruction: WideInstruction,
) -> Option<u64> {
    if instruction.result_flags() != 0 || instruction.writes_current_this() {
        return None;
    }
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    let decoded = Operation::<(), ()>::decode(instruction, DecodeContext::of(code));
    let (value, object, atom, site, strict) =
        quench_runtime::staged::meaning_fast::set_field_store(decoded.as_ref())?;
    let r = unsafe { (*cx).registers };
    if strict {
        unsafe { set_field_in_lane::<Strict>(cx, call_pc, r, object, value, (atom, site)) }
    } else {
        unsafe { set_field_in_lane::<Sloppy>(cx, call_pc, r, object, value, (atom, site)) }
    }
}

/// Apply a decoded literal effect to the innermost activation's registers.
///
/// # Safety
/// The activation owns the registers named by the effect.
pub(super) unsafe fn activation_literal_step(
    cx: *mut LaneContext,
    effect: crate::compiled::lane_words::ArrayEffect,
) -> u64 {
    use crate::compiled::lane_words::ArrayEffect;
    let r = unsafe { (*cx).registers };
    match effect {
        ArrayEffect::Make(result, allocation) => unsafe {
            hole_array_in_lane(cx, r, result, allocation)
        },
        ArrayEffect::Define {
            array,
            value,
            index,
        } => {
            if unsafe { vm(cx) }.define_literal_element(r.get(array), index as usize, r.get(value))
            {
                LANE_CALL_COMPLETED
            } else {
                LANE_CALL_MISSED
            }
        }
    }
}

/// The array of holes `allocation` makes into the register `result` over `r` (`allocation_in_lane`): `LANE_CALL_COMPLETED`
/// with the array written, `LANE_CALL_MISSED` where the lane's allocator declines.
///
/// # Safety
/// As `activation_value_step`.
unsafe fn hole_array_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    result: quench_runtime::bytecode::Register,
    allocation: quench_runtime::staged::Allocation,
) -> u64 {
    let Some(value) = (unsafe { super::lane_frame::allocation_in_lane(cx.cast(), r, allocation) })
    else {
        return LANE_CALL_MISSED;
    };
    r.set(result, value);
    LANE_CALL_COMPLETED
}

/// The indexed read `base[key]` into `destination` over the registers `r` at `ip` (`Vm::get_index`): `LANE_CALL_COMPLETED`
/// with its effect made, `LANE_CALL_LEFT` where guest code it ran made the activations frames, `LANE_CALL_MISSED` where
/// it raised; `None` for a base that is no object, or a key the lane cannot read.
///
/// # Safety
/// As `activation_value_step`.
unsafe fn element_read_in_lane(
    cx: *mut LaneContext,
    ip: Ip,
    r: Registers,
    base: quench_runtime::bytecode::Register,
    key: u16,
    destination: quench_runtime::bytecode::Register,
) -> Option<u64> {
    let object = r.get(base);
    if !unsafe { vm(cx) }.is_object_like(object) {
        return None;
    }
    let key = operand_value_in_lane(cx, r, key)?;
    let Some(value) = in_place_in_lane(cx, ip, |vm, code| vm.get_index(code, object, key)) else {
        return Some(raised_step_status(cx, r, ip));
    };
    unsafe { (*cx).registers }.set(destination, value);
    Some(unsafe { settle_step(cx, ip, r, value) })
}

/// The indexed store `base[key] = value` over the registers `r` at `ip` (`Vm::set_index_mode`), strict or sloppy as
/// the record says: `LANE_CALL_COMPLETED` with its effect made, `LANE_CALL_LEFT` where a setter it ran made the
/// activations frames, `raised_step_status` where it raised; `None` for a base that is no object.
///
/// # Safety
/// As `activation_value_step`.
unsafe fn element_write_in_lane<S: Strictness>(
    cx: *mut LaneContext,
    ip: Ip,
    r: Registers,
    value: quench_runtime::bytecode::Register,
    base: quench_runtime::bytecode::Register,
    key: quench_runtime::bytecode::Register,
) -> Option<u64> {
    let object = r.get(base);
    if !unsafe { vm(cx) }.is_object_like(object) {
        return None;
    }
    let (key, value) = (r.get(key), r.get(value));
    if in_place_in_lane(cx, ip, |vm, code| {
        vm.set_index_mode::<S>(code, object, key, value)
    })
    .is_none()
    {
        return Some(raised_step_status(cx, r, ip));
    }
    Some(unsafe { settle_step(cx, ip, r, Value::UNDEFINED) })
}

/// The element read or store `instruction` at `call_pc` of the innermost activation (`GetIndex`, `SetIndex`:
/// the staged element row's `ElementAccess`), made by the interpreter's own element access (`Vm::get_index`,
/// `Vm::set_index_mode`) over the activation's registers: `LANE_CALL_COMPLETED` with its effect made,
/// `LANE_CALL_LEFT` where guest code it ran (a getter, a setter, a key's conversion) made the activations frames,
/// `raised_step_status` where it raised; `None` for any other record, or a base that is no object.
///
/// # Safety
/// As `activation_value_step`.
unsafe fn activation_element_step(
    cx: *mut LaneContext,
    call_pc: u64,
    instruction: WideInstruction,
) -> Option<u64> {
    if instruction.result_flags() != 0 || instruction.writes_current_this() {
        return None;
    }
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    let (r, ip) = unsafe { ((*cx).registers, (*cx).base.add(call_pc as usize)) };
    let access = element_access(Operation::<(), ()>::decode(instruction, DecodeContext::of(code))?)?;
    unsafe { element_access_in_lane(cx, ip, r, access) }
}

/// The element access `access` made over the activation's registers `r` at `ip`.
unsafe fn element_access_in_lane(
    cx: *mut LaneContext,
    ip: Ip,
    r: Registers,
    access: ElementAccess,
) -> Option<u64> {
    match access {
        ElementAccess::Read {
            base,
            key,
            destination,
        } => unsafe { element_read_in_lane(cx, ip, r, base, key.0, destination) },
        ElementAccess::Write { value, base, key, strict } => {
            if strict {
                unsafe { element_write_in_lane::<Strict>(cx, ip, r, value, base, key) }
            } else {
                unsafe { element_write_in_lane::<Sloppy>(cx, ip, r, value, base, key) }
            }
        }
    }
}
