//! Named field reads and stores of an activation with no frame of its own: the cached `GetField`, `SetField`
//! and `SetThisField` steps over the activation's registers, as `Vm::get_field_cached` and `Vm::set_field_cached` make them.
use super::*;
use quench_runtime::staged::{DecodeContext, Operation, Sloppy, Strict, Strictness};

/// The object a named field read off `base` reads over the registers `r`: `this`, or the register `base` names; `None`
/// for a receiver that is no object (a primitive's read is the frame step's).
///
/// # Safety
/// `cx` is the running lane's context.
pub(super) unsafe fn field_read_receiver(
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
pub(super) unsafe fn activation_field_read(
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
    let ip = unsafe { (*cx).base.add(call_pc as usize) };
    let read = match unsafe { field_read_receiver(cx, r, base) } {
        Some(object) => in_place_in_lane(cx, ip, |vm, code| {
            vm.get_field_cached(code, object, atom, cache_site)
        }),
        // A primitive's read (a string's `length` or method, a number's method) is the VM's own named
        // read of it (`Vm::named_field_value`, which a frame's read makes too): its prototype's getter
        // re-enters as any guest call made in place does. `undefined` and `null` raise in the frame step.
        None => {
            let value = if base == quench_runtime::bytecode::FieldBase::THIS {
                return None;
            } else {
                r.get(base.register_index()?)
            };
            if value.is_undefined() || value.is_null() {
                return None;
            }
            in_place_in_lane(cx, ip, |vm, code| vm.named_field_value(code, value, atom, cache_site))
        }
    };
    let Some(value) = read else {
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
pub(super) unsafe fn set_field_in_lane<S: Strictness>(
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
pub(super) unsafe fn activation_field_write(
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
