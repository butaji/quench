//! The proved plain calls of a lane: a call of a plain callee whose record and entry the lane
//! makes without an activation value (`enter_plain_window`).
use super::*;

/// Counts a proved call's entry, which only the tier's diagnostics make (`enter_plain_window`).
#[cold]
#[inline(never)]
fn count_proved_entry_in_lane(vm: &mut Vm, target: &ScriptCallTarget) {
    let (program, function) = (target.program(), target.function);
    vm.program_state
        .programs
        .record_js_jit_lane_entry(program, function);
}

/// `enter_window_of_in_lane` of a proved plain call (`plain_call_activation` past `PLAIN_LINK`):
/// the record it would build is always plain (no general form, so no crossing; no
/// construction, settling, keeping or forwarding; an empty native prefix; a lane stack
/// window), so its header goes below the window straight from the call's words
/// (`protocol::push_plain_at`), with no `Activation` value and no `LaneStack::header_flags`
/// test. `depth` is the plain depth `LaneStack::plain_room` admitted it at.
/// The tier's entry count (`record_js_jit_lane_entry`) is made here only under diagnostics.
#[inline(always)]
#[allow(clippy::too_many_arguments)]
pub(in crate::dispatch_fast) fn enter_plain_window(
    cx: *mut LaneContext,
    vm: &mut Vm,
    r: Registers,
    ip: Ip,
    target: &ScriptCallTarget,
    callee_registers: Registers,
    depth: usize,
    argc: u16,
    this: Value,
    checked: bool,
) -> (Registers, Ip) {
    // SAFETY: the running lane's context.
    let program = unsafe { (*cx).program };
    debug_assert!(depth == vm.lanes.lane_stack.plain.depth.get());
    debug_assert!(vm.lanes.lane_stack.plain_program_holds(program));
    debug_assert!(
        callee_registers.0.addr() & HEAP_WINDOW == 0,
        "a lane stack window"
    );
    push_plain_activation(cx, vm, ip, r, target, callee_registers, depth, argc);
    enter_plain_context(cx, vm, callee_registers, target, this, checked);
    // A proved call skips the tier entry count (`enter_window_of_in_lane`'s `COUNTED`) unless the
    // tier's diagnostics count entries: then this cold branch does, so they observe the same path.
    if vm.program_state.programs.js_jit_diagnostics_enabled() {
        count_proved_entry_in_lane(vm, target);
    }
    (callee_registers, unsafe { (*target.view).start() })
}

/// Pushes the header of the proved plain activation of `target` below its window, `callee_registers`
/// (`enter_plain_window`), which the lane stack's plain frames hold at `depth`.
#[inline]
#[allow(clippy::too_many_arguments)]
fn push_plain_activation(
    cx: *mut LaneContext,
    vm: &mut Vm,
    ip: Ip,
    r: Registers,
    target: &ScriptCallTarget,
    callee_registers: Registers,
    depth: usize,
    argc: u16,
) {
    use quench_runtime::staged::protocol::{PlainHeader, push_plain_at};
    let stack: &mut LaneStack = &mut vm.lanes.lane_stack;
    // SAFETY: the running lane's context.
    let (caller_base, program) = unsafe { ((*cx).base, (*cx).program) };
    // The record `enter_window_of_in_lane` builds here keeps `argc` (`KeepingRecord::of_kept`
    // without kept values) and completes `Completion::of(false, false, false)`, `Plain`.
    let header = PlainHeader::new(
        ip.expose_provenance() as u64,
        r.0.expose_provenance() as u64,
        caller_base.expose_provenance() as u64,
        target.function,
        argc,
        0,
        target.callee.to_bits(),
    );
    push_plain_at(
        &mut quench_runtime::staged::Concrete::new(std::ptr::null()),
        stack.plain_frames_word() as u64,
        callee_registers.0.expose_provenance() as u64,
        header,
        u64::from(program.raw()),
        depth as u64,
    );
}

/// Makes `callee_registers` the running context's of a proved plain call of `target` (`enter_plain_window`):
/// its records, environment and captures, with the receiver `this` the call row bound where `checked` is not set.
#[inline]
fn enter_plain_context(
    cx: *mut LaneContext,
    vm: &mut Vm,
    callee_registers: Registers,
    target: &ScriptCallTarget,
    this: Value,
    checked: bool,
) {
    // SAFETY: the program store keeps a derived view alive with its program.
    let base = unsafe { (*target.view).records() };
    unsafe {
        (*cx).registers = callee_registers;
        (*cx).base = base;
    }
    // A call row's hand-off checked `this` where it bound it (`checked`, `call_hand_over`).
    if !checked {
        note_lane_this(vm, this, || unsafe { (*target.view).this_rows });
    }
    quench_runtime::staged::call_keeping::enter_context(
        &mut quench_runtime::staged::Concrete::new(std::ptr::null()),
        callee_registers.0.expose_provenance() as u64,
        this.to_bits(),
        target.env.to_bits(),
        target.capture.expose_provenance() as u64,
    );
}
