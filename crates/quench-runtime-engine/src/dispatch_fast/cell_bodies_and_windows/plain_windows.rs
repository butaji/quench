//! The proved plain calls of a lane: a call of a plain callee whose record and entry the lane
//! makes without an activation value (`enter_plain_window`).
use super::*;

/// Counts a proved call's entry, which only the tier's diagnostics make (`enter_plain_window`).
#[cold]
#[inline(never)]
pub(in crate::dispatch_fast) fn count_proved_entry_in_lane(
    vm: &mut Vm,
    target: &ScriptCallTarget,
) {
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
    plain_header_below_window(cx, vm, ip, r, target, callee_registers, depth, argc, 0);
    enter_plain_context(cx, vm, callee_registers, target, this, checked);
    // A proved call skips the tier entry count (`enter_window_of_in_lane`'s `COUNTED`) unless the
    // tier's diagnostics count entries: then this cold branch does, so they observe the same path.
    if vm.programs.js_jit_diagnostics_enabled() {
        count_proved_entry_in_lane(vm, target);
    }
    (callee_registers, unsafe { (*target.view).start() })
}

/// `enter_window_of_in_lane` for a proved cross-program plain call (`script_call_cross_plain_miss`):
/// writes the plain header with `CROSSES_FLAG` and its `Completion::Cross` side record directly,
/// with no `Activation` struct on the stack.
#[inline(always)]
pub(in crate::dispatch_fast) fn enter_cross_plain_window(
    cx: *mut LaneContext,
    vm: &mut Vm,
    (r, ip): (Registers, Ip),
    target: &ScriptCallTarget,
    callee_registers: Registers,
    argc: u16,
    this: Value,
) -> (Registers, Ip) {
    // SAFETY: the running lane's context.
    let caller_program = unsafe { (*cx).program };
    let depth = vm.lane_stack.plain.depth.get();
    if depth == 0 {
        vm.lane_stack.refresh_plain_bound(callee_registers.0.addr());
    }
    plain_header_below_window(
        cx,
        vm,
        ip,
        r,
        target,
        callee_registers,
        depth,
        argc,
        quench_runtime::staged::frame::CROSSES_FLAG,
    );
    vm.lane_stack
        .sides
        .get_mut()
        .push(lane_frames::Side::plain(Completion::Cross, caller_program));
    enter_plain_context(cx, vm, callee_registers, target, this, false);
    enter_program_in_lane(cx, target.program());
    (callee_registers, unsafe { (*target.view).start() })
}

/// Pushes the header of the proved plain activation of `target` below its window, `callee_registers`
/// (`enter_plain_window` / `enter_cross_plain_window`), which the lane stack's plain frames hold at `depth`.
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
    flags: u64,
) {
    use quench_runtime::staged::protocol::{PlainHeader, push_plain_at};
    let stack: &mut LaneStack = &mut vm.lane_stack;
    // SAFETY: the running lane's context.
    let (caller_base, program) = unsafe { ((*cx).base, (*cx).program) };
    let header = PlainHeader::new(
        ip.expose_provenance() as u64,
        r.0.expose_provenance() as u64,
        caller_base.expose_provenance() as u64,
        target.function,
        argc,
        flags,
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

/// Maximum arguments copied through a stack buffer when replacing an in-lane tail frame.
pub(in crate::dispatch_fast) const TAIL_CALL_MAX_ARGS: u16 = 8;

/// Caller linkage preserved when an in-lane proper tail call replaces the top plain header.
#[derive(Clone, Copy)]
pub(in crate::dispatch_fast) struct TailCaller {
    pub(in crate::dispatch_fast) had_side: bool,
    pub(in crate::dispatch_fast) caller_program: ProgramId,
}

#[inline(always)]
fn plain_tail_frame_ready(vm: &Vm, r: Registers) -> bool {
    !vm.execution.interrupt.is_termination_requested()
        && !vm.scope.with_entered
        && vm.lane_stack.plain.depth.get() != 0
        && vm.lane_stack.plain.registers.get() == r.0
        && r.0.addr() & HEAP_WINDOW == 0
        && !top_frame_has_cleanup(vm)
}

#[inline(always)]
fn unsided_tail_caller(cx: *mut LaneContext, vm: &Vm, r: Registers) -> Option<TailCaller> {
    let (call, _, _) = r.plain_caller();
    if vm.lane_stack.callback_return.returns(call).is_some()
        || vm.lane_stack.callback_return.steps_return(call)
    {
        return None;
    }
    Some(TailCaller {
        had_side: false,
        // SAFETY: the running lane context outlives this tail check.
        caller_program: unsafe { (*cx).program },
    })
}

#[inline(always)]
fn sided_tail_caller(vm: &Vm) -> Option<TailCaller> {
    let side = vm.lane_stack.innermost_side()?;
    let eligible = side.native == lane_frames::NO_NATIVE
        && side.record.is_null()
        && matches!(side.completion, Completion::Plain | Completion::Cross)
        && matches!(side.payload, SidePayload::None);
    eligible.then_some(TailCaller {
        had_side: true,
        caller_program: side.caller_program,
    })
}

#[inline(always)]
pub(in crate::dispatch_fast) fn replaceable_tail_caller(
    cx: *mut LaneContext,
    vm: &Vm,
    r: Registers,
) -> Option<TailCaller> {
    if !plain_tail_frame_ready(vm, r) {
        return None;
    }
    let packed = quench_runtime::staged::call_complete::frame_packed(
        &mut quench_runtime::staged::Concrete::new(std::ptr::null()),
        r.0.expose_provenance() as u64,
    );
    let non_tail_header =
        quench_runtime::staged::frame::BODY_FLAG | quench_runtime::staged::frame::NATIVE_FLAG;
    if packed & non_tail_header != 0 {
        return None;
    }
    if quench_runtime::staged::call_complete::concrete_side_completion(packed).sided {
        sided_tail_caller(vm)
    } else {
        unsided_tail_caller(cx, vm, r)
    }
}

#[inline(always)]
pub(in crate::dispatch_fast) fn tail_window_top(
    vm: &Vm,
    r: Registers,
    slots: usize,
) -> Option<*mut Value> {
    let new_top = r.0.wrapping_add(slots);
    let guard = lane_values::CONTEXT * std::mem::size_of::<Value>();
    new_top
        .addr()
        .checked_add(guard)
        .filter(|&limit| limit <= vm.lane_stack.values.span().end)
        .map(|_| new_top)
}

#[inline(always)]
pub(in crate::dispatch_fast) fn commit_tail_header(
    cx: *mut LaneContext,
    vm: &mut Vm,
    r: Registers,
    caller: TailCaller,
    target: &ScriptCallTarget,
    argc: u16,
    environment: bool,
) {
    let target_program = target.program();
    let completion = if target_program != caller.caller_program {
        Completion::Cross
    } else {
        Completion::Plain
    };
    let flags = lane_frames::Side::flags_for(false, environment, completion, std::ptr::null_mut());
    update_tail_side(vm, caller, completion, environment, flags);
    vm.lane_stack.frames_changed();
    quench_runtime::staged::protocol::replace_plain_tail(
        &mut quench_runtime::staged::Concrete::new(std::ptr::null()),
        r.0.expose_provenance() as u64,
        quench_runtime::staged::protocol::plain_packed(target.function, argc, flags),
        target.callee.to_bits(),
    );
    if target_program != unsafe { (*cx).program } {
        crate::dispatch_fast::kept_arguments::enter_program_in_lane(cx, target_program);
    }
    if vm.programs.js_jit_diagnostics_enabled() {
        count_proved_entry_in_lane(vm, target);
    }
}

#[inline(always)]
fn update_tail_side(
    vm: &mut Vm,
    caller: TailCaller,
    completion: Completion,
    environment: bool,
    flags: u64,
) {
    let sides = vm.lane_stack.sides.get_mut();
    if flags == 0 {
        if caller.had_side {
            sides.pop();
        }
        vm.lane_stack.plain.program.set(caller.caller_program);
        return;
    }
    let side = lane_frames::Side {
        environment,
        ..lane_frames::Side::plain(completion, caller.caller_program)
    };
    if caller.had_side {
        *sides.last_mut().expect("sided tail caller") = side;
    } else {
        sides.push(side);
    }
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
    let args_ok = argc <= TAIL_CALL_MAX_ARGS
        && (argc <= target.params || target.drops_extra_arguments());
    if !plain_tail_entry_eligible(target.entry) || !args_ok {
        return None;
    }
    let caller = replaceable_tail_caller(cx, vm, r)?;
    let slots = usize::from(target.registers) + lane_values::CONTEXT;
    let new_top = tail_window_top(vm, r, slots)?;
    let copied = usize::from(argc.min(target.params));
    let mut saved = [Value::UNDEFINED; TAIL_CALL_MAX_ARGS as usize];
    // SAFETY: `passed` holds `argc` caller arguments; `saved` avoids aliasing while reusing `r.0`.
    unsafe {
        std::ptr::copy_nonoverlapping(passed, saved.as_mut_ptr(), copied);
        std::ptr::copy_nonoverlapping(saved.as_ptr(), r.0, copied);
        for slot in copied..slots {
            r.0.add(slot).write(Value::UNDEFINED);
        }
        vm.lane_stack.values.set_top(new_top);
    }
    commit_tail_header(cx, vm, r, caller, target, argc, false);
    enter_plain_context(cx, vm, r, target, this, false);
    Some((r, unsafe { (*target.view).start() }))
}
