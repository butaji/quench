//! The proved plain calls of a lane: a call of a plain callee whose record and entry the lane
//! makes without an activation value (`enter_plain_window`).
use super::*;

/// Counts a proved call's entry, which only the tier's diagnostics make (`enter_plain_window`).
#[cold]
#[inline(never)]
fn count_proved_entry_in_lane(vm: &mut Vm, target: &ScriptCallTarget) {
    let (program, function) = (target.program(), target.function);
    vm.programs.record_js_jit_lane_entry(program, function);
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
    debug_assert!(depth == vm.lane_stack.plain.depth.get());
    debug_assert!(vm.lane_stack.plain_program_holds(program));
    debug_assert!(
        callee_registers.0.addr() & HEAP_WINDOW == 0,
        "a lane stack window"
    );
    plain_header_below_window(cx, vm, ip, r, target, callee_registers, depth, argc);
    enter_plain_context(cx, vm, callee_registers, target, this, checked);
    // A proved call skips the tier entry count (`enter_window_of_in_lane`'s `COUNTED`) unless the
    // tier's diagnostics count entries: then this cold branch does, so they observe the same path.
    if vm.programs.js_jit_diagnostics_enabled() {
        count_proved_entry_in_lane(vm, target);
    }
    (callee_registers, unsafe { (*target.view).start() })
}

/// Pushes the header of the proved plain activation of `target` below its window, `callee_registers`
/// (`enter_plain_window`), which the lane stack's plain frames hold at `depth`.
#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn plain_header_below_window(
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
    let stack: &mut LaneStack = &mut vm.lane_stack;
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
#[inline(always)]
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

fn plain_tail_header_clean(vm: &Vm, r: Registers) -> bool {
    if vm.lane_stack.plain.depth.get() == 0
        || vm.lane_stack.plain.registers.get() != r.0
        || (r.0.addr() & HEAP_WINDOW != 0)
    {
        return false;
    }
    let mut stage = quench_runtime::staged::Concrete::new(std::ptr::null());
    let packed = quench_runtime::staged::call_complete::frame_packed(
        &mut stage,
        r.0.expose_provenance() as u64,
    );
    quench_runtime::staged::call_complete::completes_plainly(&mut stage, packed)
        && !top_frame_has_cleanup(vm)
}

fn plain_tail_entry_eligible(entry: CallEntry) -> bool {
    matches!(
        entry,
        CallEntry::Activates
            | CallEntry::Leaf
            | CallEntry::CaptureLeaf
            | CallEntry::ContextLeaf
            | CallEntry::ThisLeaf
            | CallEntry::Reads
            | CallEntry::ReadsElement
            | CallEntry::ForwardsRead
            | CallEntry::ReadsCapture
            | CallEntry::ReadsThis
            | CallEntry::AppendsCapture
    )
}

fn plain_tail_eligible(
    cx: *mut LaneContext,
    vm: &Vm,
    r: Registers,
    target: &ScriptCallTarget,
    argc: u16,
) -> Option<*mut Value> {
    let blocked = vm.execution.interrupt.is_termination_requested() || vm.scope.with_entered;
    let same_program =
        plain_tail_entry_eligible(target.entry) && target.program() == unsafe { (*cx).program };
    let args_ok = argc <= FIXED_ARGUMENT_COPIES
        && (argc <= target.params || target.drops_extra_arguments());
    if blocked || !same_program || !args_ok || !plain_tail_header_clean(vm, r) {
        return None;
    }
    let slots = usize::from(target.registers) + lane_values::CONTEXT;
    let new_top = r.0.wrapping_add(slots);
    let guard = lane_values::CONTEXT * std::mem::size_of::<Value>();
    new_top
        .addr()
        .checked_add(guard)
        .filter(|&limit| limit <= vm.lane_stack.values.span().end)
        .map(|_| new_top)
}

fn top_frame_has_cleanup(vm: &Vm) -> bool {
    let total = vm.lane_stack.activation_count();
    vm.lane_stack
        .iterators
        .last()
        .is_some_and(|&(idx, _)| idx + 1 >= total)
        || vm
            .lane_stack
            .with_objects
            .last()
            .is_some_and(|&(idx, _)| idx + 1 >= total)
        || vm
            .lane_stack
            .records
            .last()
            .is_some_and(|&(idx, _)| idx + 1 >= total)
}

/// Replaces the running plain frame in place for an in-lane proper tail call to `target`.
#[inline]
pub(in crate::dispatch_fast) fn tail_call_plain_in_lane(
    cx: *mut LaneContext,
    vm: &mut Vm,
    r: Registers,
    target: &ScriptCallTarget,
    passed: *const Value,
    argc: u16,
    this: Value,
) -> Option<(Registers, Ip)> {
    let new_top = plain_tail_eligible(cx, vm, r, target, argc)?;
    let copied = usize::from(argc.min(target.params));
    let mut saved = [Value::UNDEFINED; FIXED_ARGUMENT_COPIES as usize];
    // SAFETY: `passed` holds `argc` caller arguments; `saved` avoids aliasing while reusing `r.0`.
    unsafe {
        std::ptr::copy_nonoverlapping(passed, saved.as_mut_ptr(), copied);
        std::ptr::copy_nonoverlapping(saved.as_ptr(), r.0, copied);
        let slots = usize::from(target.registers) + lane_values::CONTEXT;
        for slot in copied..slots {
            r.0.add(slot).write(Value::UNDEFINED);
        }
        vm.lane_stack.values.set_top(new_top);
    }
    quench_runtime::staged::protocol::replace_plain_tail(
        &mut quench_runtime::staged::Concrete::new(std::ptr::null()),
        r.0.expose_provenance() as u64,
        quench_runtime::staged::protocol::plain_packed(target.function, argc, 0),
        target.callee.to_bits(),
    );
    enter_plain_context(cx, vm, r, target, this, false);
    if vm.programs.js_jit_diagnostics_enabled() {
        count_proved_entry_in_lane(vm, target);
    }
    Some((r, unsafe { (*target.view).start() }))
}
