//! Element reads and stores of an activation with no frame of its own (`GetIndex`, `SetIndex`), and the
//! hole array of a literal, over the activation's registers.
use super::*;
use quench_runtime::staged::meaning_fast::{ElementAccess, element_access};
use quench_runtime::staged::{DecodeContext, Operation, Sloppy, Strict, Strictness};

/// The array of holes `allocation` makes into the register `result` over `r` (`allocation_in_lane`): `LANE_CALL_COMPLETED`
/// with the array written, `LANE_CALL_MISSED` where the lane's allocator declines.
///
/// # Safety
/// As `activation_value_step`.
pub(super) unsafe fn hole_array_in_lane(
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
pub(super) unsafe fn element_read_in_lane(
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
pub(super) unsafe fn element_write_in_lane<S: Strictness>(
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
pub(super) unsafe fn activation_element_step(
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
pub(super) unsafe fn element_access_in_lane(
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
