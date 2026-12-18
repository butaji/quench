//! The resolutions of `script_call_cross_miss` (a call into another program) and `native_call_miss`,
//! mirroring `cross_call_misses.rs` and `call_misses.rs` on the interpreter-thread branch.

use super::*;
use crate::dispatch_fast::proof::{self, Why};
use quench_runtime::staged::call_activation::step_activation_of;

/// `script_call_cross_miss`: the decision of a call of another program's callee.
pub(crate) fn resolve_script_call_cross_miss(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    view: Carried,
) -> RowOutcome {
    if !unsafe { hosts_script_calls_in_lane(cx) } {
        return RowOutcome::Exit(LaneExit::At((ip) as usize));
    }
    let vm = unsafe { vm(cx) };
    let callee = r.get(Register::from_raw(i.b));
    if constructing_in_lane(vm, callee) {
        return RowOutcome::Sibling(lane_row!(native_call_miss));
    }
    let Some(target) = vm.linked_cross_call_entry(callee, &i.call_link) else {
        return widen_cross_call(i);
    };
    // SAFETY: as `Vm::script_call_entry`; nothing below resolves a target or collects.
    let target = unsafe { &*target };
    if let Some(outcome) = frame_or_leaf_cross(cx, r, ip, i, target) {
        return outcome;
    }
    let Some(this) = call_this_in_lane(vm, target, r.get(Register::from_raw(i.c))) else {
        return RowOutcome::Exit(LaneExit::At((ip) as usize));
    };
    let argc = ImmediateLayout::argument_count(i.imm());
    let plain = target.entry == CallEntry::Activates
        && !i.returns_from_frame()
        && argc <= FIXED_ARGUMENT_COPIES
        && quench_runtime::staged::call::concrete_fits(u64::from(target.params), u64::from(argc))
        && activation_room_in_lane(vm, target);
    if plain {
        return cross_plain_activation(cx, r, ip, i, target, this, argc);
    }
    cross_general_activation(cx, r, ip, i, view, target, this)
}

/// Widens a cross-program call site whose linked entry no longer matches back to the
/// unlinked script call form, clearing the stale `cross_targets` link first.
fn widen_cross_call(i: &LaneInstruction) -> RowOutcome {
    i.call_link.set(NO_CALL_LINK);
    let row = script_call_handler(i.imm());
    let after = lane_row!(script_call_prove_miss::<ANY_ARGC, false>);
    RowOutcome::Requicken(row, Why::WIDEN, Then::Sibling(after))
}

/// The cross call of a target that takes a frame (by the frame call row), or of a leaf, which runs on
/// a window without an activation, as its own program's calls run it. `None` for any other target.
fn frame_or_leaf_cross(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    target: &ScriptCallTarget,
) -> Option<RowOutcome> {
    if target.entry.takes_frame_across() {
        return Some(match frame_call_form(cx, ip, i) {
            Some(row) => RowOutcome::Sibling(row),
            None => RowOutcome::Exit(LaneExit::At((ip) as usize)),
        });
    }
    let (registers, base) = leaf_calls::cross_leaf_call_in_lane(cx, r, ip, i, target)?;
    Some(RowOutcome::Resume(Resumed::At(registers, base, Carried::script(cx))))
}

/// A plain activation of a window the fixed copies take, not completing its caller: the site proves the
/// plain form and requickens to `cross_plain_handler(argc)` before the callee's program is entered.
fn cross_plain_activation(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    target: &ScriptCallTarget,
    this: Value,
    argc: u16,
) -> RowOutcome {
    // SAFETY: `ip` is this call record of the running region.
    unsafe { proof::calls::plain_link(cx, ip, i) };
    requicken(cx, ip, cross_plain_handler(argc), Why::INSTALL);
    let arguments = ImmediateLayout::call_window_base(i.imm());
    // SAFETY: the record's window of `r` holds its values.
    let passed = unsafe { r.0.add(arguments.index()).cast_const() };
    let (registers, base) = LanePlainEntry::<true, false>::new(cx, (r, ip), target, passed, (this, false))
        .enter(argc);
    RowOutcome::Resume(Resumed::At(registers, base, Carried::script(cx)))
}

/// The general cross activation: an environment target, a keeping target, or a plain activation.
fn cross_general_activation(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    view: Carried,
    target: &ScriptCallTarget,
    this: Value,
) -> RowOutcome {
    let arguments = ImmediateLayout::call_window_base(i.imm());
    let activated = if target.entry == CallEntry::Environment {
        // SAFETY: the call's window is registers of the running function.
        let passed = unsafe { call_window_in_lane(r, i) };
        let mut call = LaneEnvironmentCall { cx, r, ip, target, passed, this, constructs: false };
        step_activation_of(&mut read_stage(cx), &mut call, ())
    } else if target.forwards() {
        let arguments = ActivationArguments::Window(arguments);
        activate_keeping_in_lane::<true>(cx, r, ip, target, arguments, this, false, None)
    } else {
        let mut call = LanePlainActivation::new(cx, r, ip, target, arguments, (this, false));
        step_activation_of(&mut read_stage(cx), &mut call, ())
    };
    RowOutcome::Resume(Resumed::of_activation(activated, Carried::script_in(cx, view)))
}

/// `native_call_miss`: the decision of a call of a native the running frame calls in place, or of a
/// script callee the frame call row takes.
pub(crate) fn resolve_native_call_miss(cx: *mut LaneContext, r: Registers, ip: Ip, i: &LaneInstruction) -> RowOutcome {
    let vm = unsafe { vm(cx) };
    let native = match vm.function_record(r.get(Register::from_raw(i.b))).map(FunctionRecord::kind) {
        Some(FunctionKind::Native(native)) => native,
        _ => {
            return match frame_call_row(cx, i) {
                Some(row) => RowOutcome::Sibling(row),
                None => RowOutcome::Exit(LaneExit::At((ip) as usize)),
            };
        }
    };
    if matches!(native, Native::FunctionCall | Native::FunctionBoundCall) {
        return RowOutcome::Sibling(lane_row!(function_call_miss));
    }
    if matches!(native, Native::FunctionApply | Native::ReflectApply) {
        return RowOutcome::Sibling(lane_row!(apply_call_miss));
    }
    if native == Native::ReflectGet {
        return RowOutcome::Sibling(reflect_get_call_handler());
    }
    native_resumed(cx, r, ip, i, native)
}

/// `host_leaf_call_miss`: the linked leaf's value completes the call in place (the leaf raising
/// leaves at the call, which the general path runs again in full); another callee takes
/// `resolve_native_call_miss`.
pub(crate) fn resolve_host_leaf_call(cx: *mut LaneContext, r: Registers, ip: Ip, i: &LaneInstruction) -> RowOutcome {
    let vm = unsafe { vm(cx) };
    let callee = r.get(Register::from_raw(i.b));
    let receiver = r.get(Register::from_raw(i.c));
    // SAFETY: the call's window is registers of the running function; a leaf runs no guest code.
    let args = unsafe { crate::dispatch_fast::lane_native_calls::call_window_in_lane(r, i) };
    match vm.linked_leaf_host_value(callee, i.call_link.get(), receiver, args) {
        Some(value) => {
            crate::dispatch_fast::note_allocation(vm);
            RowOutcome::Resume(native_complete_in_lane(cx, ip, i, value))
        }
        None => resolve_native_call_miss(cx, r, ip, i),
    }
}

/// The natives whose call resumes in their own handler, else the native's value completes in place.
fn native_resumed(cx: *mut LaneContext, r: Registers, ip: Ip, i: &LaneInstruction, native: Native) -> RowOutcome {
    let own = if native == Native::HostFunction {
        crate::dispatch_fast::call_misses::forward_return_window(cx, r, ip, i)
    } else if native == Native::AsyncGeneratorNext {
        async_requests::async_generator_next_in_lane(cx, r, ip, i)
    } else if native == Native::AsyncGeneratorThrow {
        async_requests::async_generator_throw_in_lane(cx, r, ip, i)
    } else if native == Native::WasmExportedFunction {
        lane_wasm_export_frame(cx, r, ip, i)
    } else {
        None
    };
    if let Some(resumed) = own {
        return RowOutcome::Resume(resumed);
    }
    let completed = native_call_value_in_lane(cx, r, ip, i, native)
        .map_or_else(|resumed| resumed, |value| native_complete_in_lane(cx, ip, i, value));
    RowOutcome::Resume(completed)
}
