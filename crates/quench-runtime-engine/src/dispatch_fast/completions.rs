//! Lane activations' completions: what a return yields to the call it completes, by the
//! completion its activation was made with (`Completion`).
use quench_runtime::staged::Arenas;
use super::*;
use quench_runtime::staged::Concrete;
use quench_runtime::staged::call_complete::{
    concrete_admits_returning_call, concrete_returning_this, concrete_returns_callee_completion,
    concrete_settles_in_lane, concrete_settles_without_promise, concrete_write_call_result,
};
#[path = "completions/chain.rs"]
mod chain;
#[path = "completions/script_return.rs"]
mod script_return;
pub(super) use chain::LaneChain;
pub(crate) use script_return::LaneScriptReturn;

/// The completion of the innermost activation with `value`, which the record at `ip`
/// returns, past the common return (`complete_plain_activation_in_lane`), by what it yields to
/// its call: a native's callback ends the run (`complete_native_callback_in_lane`), a plain
/// activation completes a run of returning calls (`return f(...)`,
/// `call_return::step_returning_chain_of`), another program's activation enters its caller's program
/// (`call_return::step_cross_return_of`), and any other completion, or any of these past its
/// common form, completes as `complete_activation_in_lane` completes it. `None` when no
/// activation runs: the running function is a VM frame.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn complete_returning_in_lane(
    cx: *mut LaneContext,
    ip: Ip,
    value: Value,
) -> Option<Resumed> {
    let vm = unsafe { vm(cx) };
    // The innermost's completion read where it is: a header's side record names it, or the
    // header alone (`Plain`, or a trampoline's), or a record (no spill and no record built,
    // one-frame-one-call.md F4).
    let completion = vm
        .lane_stack
        .top_frame()
        .and_then(|frame| frame.completion());
    // An array step, a return per element, is tested first.
    if completion == Some(Completion::ArrayStep) {
        return step_array_iteration_in_place_in_lane(cx, value);
    }
    complete_by_kind_in_lane(cx, ip, value, completion)
}

/// `complete_returning_in_lane` past its array step, by the innermost's `completion`: the settling
/// and constructing returns take their own form, the others their common one.
fn complete_by_kind_in_lane(
    cx: *mut LaneContext,
    ip: Ip,
    value: Value,
    completion: Option<Completion>,
) -> Option<Resumed> {
    match completion {
        Some(Completion::SettlesPromise) => {
            return_from_in_lane::<false, false, false, true>(cx, value)
                .map(|(r, next)| Resumed::At(r, next, Carried::script(cx)))
        }
        // A construction whose result its caller returns (`return new C(…)`) completes the
        // chain as any activation does, its receiver substituted (`setters::completed_value`).
        Some(Completion::Constructs) => {
            return_from_in_lane::<false, false, true, false>(cx, value)
                .map(|(r, next)| Resumed::At(r, next, Carried::script(cx)))
                .or_else(|| complete_activation_in_lane(cx, ip, value))
        }
        // An instance initializer a `super(...)` ran returns to the derived activation that bound `this`.
        Some(Completion::InitializesThis) => super::derived_frames::initializer_returned_in_lane(cx),
        // A parent a `super(...)` runs binds `this` in its caller (`derived_frames::super_constructed_in_lane`).
        Some(Completion::SuperConstructs) => super::derived_frames::super_constructed_in_lane(cx, value)
            .or_else(|| complete_activation_in_lane(cx, ip, value)),
        // Only a plain or crossing innermost can start a returning chain (`call_return::returning_chain`): any other
        // completion, read once above, skips its walk.
        Some(Completion::Plain | Completion::Cross) => {
            common_completion_in_lane(cx, ip, value, completion)
                .or_else(|| complete_activation_in_lane(cx, ip, value))
        }
        _ => common_completion_in_lane(cx, ip, value, completion)
            .or_else(|| complete_unchained_in_lane(cx, ip, value)),
    }
}

/// The common return of the innermost activation with `completion`, which
/// `complete_activation_in_lane` completes where it yields `None`.
fn common_completion_in_lane(
    cx: *mut LaneContext,
    ip: Ip,
    value: Value,
    completion: Option<Completion>,
) -> Option<Resumed> {
    match completion {
        // A callback's record: one still a plain header returned through its trampoline.
        Some(Completion::ReturnsToNative) => complete_native_callback_in_lane(cx, value),
        Some(Completion::Cross) => {
            quench_runtime::staged::call_return::step_cross_return_of(&mut LaneChain { cx }, value)
        }
        Some(Completion::ReadsTrapped) => complete_trapped_read_in_lane(cx, ip, value),
        // A plain activation's chain is `complete_activation_in_lane`'s own.
        _ => None,
    }
}

/// `complete_returning_in_lane` of a proxy `get` trap's activation (`Completion::ReadsTrapped`)
/// whose read keeps its result: the read's register takes the trap's result, in the
/// caller's program, which a trap of another program's library leaves for. A result the
/// target's invariants may refuse returns from the trap's frame, whose pending call checks
/// it; a read that returns its value (`RETURN_REGISTER`) takes `complete_activation_in_lane`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn complete_trapped_read_in_lane(cx: *mut LaneContext, ip: Ip, value: Value) -> Option<Resumed> {
    let vm = unsafe { vm(cx) };
    // The trap's frame read where it is (no spill, one-frame-one-call.md F4).
    let top = vm.lane_stack.top_frame();
    if proxy_traps::trap_result_needs_general_path(
        vm,
        top.map_or(SidePayload::None, |frame| frame.payload()),
        value,
    ) {
        return Some(Resumed::Exit(frame_return(vm, ip, value)));
    }
    // SAFETY: the call record belongs to the caller's live view.
    if concrete_returns_callee_completion(Register::from_raw(unsafe { (*top?.call()).a })) {
        return None;
    }
    let frame = vm.lane_stack.pop_activation()?;
    let (caller_memory, _) = restore_caller_in_lane(cx, &frame);
    if frame.caller_program() != unsafe { (*cx).program } {
        enter_program_in_lane(cx, frame.caller_program());
    }
    Some(resume_after_call_in_lane(&frame, caller_memory, value))
}

/// How many plain activations, innermost first from the one on `window`, return their callee's
/// completion before one whose header returns plainly into a call that keeps it; `None` where
/// the run ends any other way. Reads headers only.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn returning_plain_run(cx: *mut LaneContext, mut window: Registers) -> Option<usize> {
    let depth = unsafe { vm(cx) }.lane_stack.plain.depth.get();
    let stage = &mut read_stage(cx);
    for above in 0..depth {
        let packed = quench_runtime::staged::call_complete::frame_packed(
            stage,
            window.0.expose_provenance() as u64,
        );
        if !quench_runtime::staged::call_complete::completes_plainly(stage, packed) {
            return None;
        }
        let (call, caller_registers, _) = window.plain_caller();
        // SAFETY: the call record belongs to the caller's live view.
        let destination = unsafe { (*call).a };
        if !quench_runtime::staged::call_complete::returns_callee_completion(
            stage,
            u64::from(destination),
        ) {
            return (above != 0).then_some(above);
        }
        window = caller_registers;
    }
    None
}

/// The result word of the call record `call` a plain frame's header names, for the staged returns.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn plain_destination(_: &mut Concrete<Arenas>, call: u64) -> u64 {
    // SAFETY: a plain frame's call record belongs to the caller's live view (a trampoline's header
    // names the trampoline's record, which keeps its result).
    u64::from(unsafe { (*std::ptr::with_exposed_provenance::<LaneInstruction>(call as usize)).a })
}

/// The plain return of the innermost activation running on `window` (`call_complete::step_plain_return_of`):
/// a plain frame whose header completes it (no side flag, and a call that keeps its result, or any call
/// where `INTO_BODY`) pops, its caller's result register takes `value`, and its window is released.
/// `None`, which changes nothing, for any other frame: a side record's completion (`return_from_in_lane`),
/// a returning call's chain (`return_chain_in_lane`), or a record. It makes no call.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn lane_return_header<const INTO_BODY: bool>(
    cx: *mut LaneContext,
    window: Registers,
    value: Value,
) -> Option<(Registers, Ip)> {
    let stack: &mut LaneStack = &mut unsafe { vm(cx) }.lane_stack;
    debug_check_running_window(cx, stack, window);
    let plain = (&raw const stack.plain).expose_provenance() as u64;
    let caller = quench_runtime::staged::call_complete::step_plain_return_of(
        &mut read_stage(cx),
        plain,
        window.0.expose_provenance() as u64,
        value.to_bits(),
        INTO_BODY,
        plain_destination,
        (),
    )?;
    stack.frames_changed();
    // SAFETY: a plain window is the lane stack's own, so its release is the top's move.
    unsafe { stack.values.set_top(window.0) };
    let registers = Registers(std::ptr::with_exposed_provenance_mut(
        caller.registers as usize,
    ));
    unsafe {
        ((*cx).registers, (*cx).base) = (
            registers,
            std::ptr::with_exposed_provenance(caller.base as usize),
        )
    };
    Some((
        registers,
        following(std::ptr::with_exposed_provenance(caller.call as usize)),
    ))
}

/// Debug check that `window` is the lane stack's running plain window whenever one runs.
#[inline]
fn debug_check_running_window(cx: *mut LaneContext, stack: &LaneStack, window: Registers) {
    debug_assert!(
        stack.plain.depth.get() == 0
            || (stack.plain.registers.get() == window.0
                && unsafe { (*cx).registers }.0 == window.0)
    );
}

/// The activations a lane run may hold while a host permitting proper tail calls makes a strict
/// caller's terminal call in place: under it the call runs in the lane and its caller completes
/// with it; at it the call takes the general dispatch path, which retires the caller's frame. A
/// tail-recursive loop's space so stays bounded by this many activations beyond its frames.
const PROPER_TAIL_LANE_ACTIVATIONS: usize = 64;

/// Whether a call record that returns its callee's completion runs in the lane: from an
/// activation, which completes in turn, or from the frame, which the general loop then
/// completes with the value (`frame_return`). A host permitting proper tail calls sends
/// a strict caller's terminal calls to the general dispatch path once the lane holds
/// `PROPER_TAIL_LANE_ACTIVATIONS`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn returning_call_admitted(cx: *mut LaneContext) -> bool {
    let vm = unsafe { vm(cx) };
    let proper = vm.profile.proper_tail_calls;
    // The running function's strictness is read only where proper tail calls are on.
    let strict = proper && running_body_in_lane(cx).strict;
    concrete_admits_returning_call(proper, strict)
        || vm.lane_stack.activation_count() < PROPER_TAIL_LANE_ACTIVATIONS
}

/// The frame's own call record at `call` returns `value`, its callee's completion: the
/// general loop returns it from the frame at that instruction (`Vm::returned_in_lane`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn frame_return(vm: &mut Vm, call: Ip, value: Value) -> Ip {
    vm.lane.completion.set(LaneCompletion::Returned(value));
    exit(context_in_lane(), LaneExit::At((call) as usize))
}

/// Complete the innermost lane activation with `value` when it is the common return
/// (`call_return::step_activation_return_of`): a JavaScript activation of the running program's caller yielding
/// `value` to its call's result register. Each step loads or stores, so a handler returning
/// through it saves no registers. `None`, which changes nothing, leaves every other completion
/// to `complete_activation_in_lane`. A return record of a leaf's records (`LEAF`,
/// `LaneView::specialize_leaf_returns`) completes the running leaf call first
/// (`complete_leaf_in_lane`); with no leaf running (a call that took no leaf entry), it returns
/// as any record does.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn complete_plain_activation_in_lane<const LEAF: u8>(
    cx: *mut LaneContext,
    value: Value,
) -> Option<Resumed> {
    let returned = quench_runtime::staged::call_return::step_activation_return_of(
        &mut LaneScriptReturn::<LEAF>::running(cx),
        value,
    )?;
    Some(resumed_script(cx, returned))
}

pub(crate) const fn select_complete_plain_activation(
    leaf: u8,
) -> fn(*mut LaneContext, Value) -> Option<Resumed> {
    use quench_runtime::staged::call_leaf::{
        CAPTURE_LEAF, CONTEXT_LEAF, NOT_LEAF, PLAIN_LEAF, THIS_LEAF,
    };
    match leaf {
        PLAIN_LEAF => complete_plain_activation_in_lane::<PLAIN_LEAF>,
        CAPTURE_LEAF => complete_plain_activation_in_lane::<CAPTURE_LEAF>,
        CONTEXT_LEAF => complete_plain_activation_in_lane::<CONTEXT_LEAF>,
        THIS_LEAF => complete_plain_activation_in_lane::<THIS_LEAF>,
        _ => complete_plain_activation_in_lane::<NOT_LEAF>,
    }
}

/// The completion of a `Return` record of leaf form `LEAF` past its one op (`step_return_past_op_of`),
/// from the running activation.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn complete_past_op_in_lane<const LEAF: u8>(
    cx: *mut LaneContext,
    value: Value,
) -> Option<Resumed> {
    let returned = quench_runtime::staged::call_return::step_return_past_op_of(
        &mut LaneScriptReturn::<LEAF>::running(cx),
        value,
    )?;
    Some(resumed_script(cx, returned))
}

pub(crate) const fn select_complete_past_op(
    leaf: u8,
) -> fn(*mut LaneContext, Value) -> Option<Resumed> {
    use quench_runtime::staged::call_leaf::{
        CAPTURE_LEAF, CONTEXT_LEAF, NOT_LEAF, PLAIN_LEAF, THIS_LEAF,
    };
    match leaf {
        PLAIN_LEAF => complete_past_op_in_lane::<PLAIN_LEAF>,
        CAPTURE_LEAF => complete_past_op_in_lane::<CAPTURE_LEAF>,
        CONTEXT_LEAF => complete_past_op_in_lane::<CONTEXT_LEAF>,
        THIS_LEAF => complete_past_op_in_lane::<THIS_LEAF>,
        _ => complete_past_op_in_lane::<NOT_LEAF>,
    }
}

/// The completion of a `Return` record of leaf form `LEAF` in the lane: its one op from the record's
/// `window` (`step_return_one_op_of`), else past it (`complete_past_op_in_lane`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn return_record_in_lane<const LEAF: u8>(
    cx: *mut LaneContext,
    window: Registers,
    value: Value,
) -> Option<Resumed> {
    // SAFETY: `cx` points to the active `LaneContext`, whose `vm` outlives every lane call.
    unsafe { (*(*cx).vm).reset_extra_returns_if_set() };
    super::lane_returns::return_counted_in_lane::<LEAF>(cx, window, value)
}

/// Where a script return continues: its caller's registers and next record, in script memory.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn resumed_script(cx: *mut LaneContext, (registers, next): (Registers, Ip)) -> Resumed {
    Resumed::At(
        registers,
        next,
        Carried {
            memory: MemoryView::script(cx),
            integers: quench_runtime::value::IntegerEncoding::TAG,
            acc: Slot::of(Value::UNDEFINED),
        },
    )
}

/// `complete_activation_in_lane` of a native's callback (`Completion::ReturnsToNative`): the
/// native's caller state restored, the run ends with `value`, which the native receives. Only a
/// callback's record reaches it: one that keeps its values, a gathering one, or a plain header a
/// spill made a record (`LaneStack::spill_plain`). A callback still a plain header returns
/// through its trampoline instead (`callback_trampoline_returned`), which ends the run the same way.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn complete_native_callback_in_lane(
    cx: *mut LaneContext,
    value: Value,
) -> Option<Resumed> {
    let vm = unsafe { vm(cx) };
    // The callback read where it is, then popped where it is (`LaneStack::pop_activation`): no
    // spill, and a header's pop builds no record.
    if vm.lane_stack.top_frame()?.completion() != Some(Completion::ReturnsToNative) {
        return None;
    }
    let frame = vm.lane_stack.pop_activation()?;
    restore_caller_in_lane(cx, &frame);
    vm.lane
        .completion
        .set(LaneCompletion::NativeReturned(value));
    Some(Resumed::Exit(exit(cx, LaneExit::At((frame.call()) as usize))))
}

/// Restore the lane state the caller of the returning frame (`frame`, its return words) runs
/// with, as its return does: the lane stack below its window, the caller's registers, records
/// and memory, and a JavaScript caller's context words stay below its registers. Returns the
/// caller's memory and the returning frame's receiver (`staged::call_complete::returning_this`),
/// which the context held while it ran.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn restore_caller_in_lane(
    cx: *mut LaneContext,
    frame: &ActivationView,
) -> (MemoryView, Value) {
    let vm = unsafe { vm(cx) };
    // SAFETY: the values hold no drop glue.
    unsafe { vm.lane_stack.values.release_window(frame.window_word()) };
    let caller_memory = frame.caller_memory(cx);
    // The returning frame's receiver, its window's context word.
    let this = concrete_returning_this(frame.window_ptr().expose_provenance() as u64);
    unsafe {
        (*cx).registers = frame.caller_registers();
        (*cx).base = frame.caller_base();
        (*cx).memory = caller_memory;
    }
    (caller_memory, this)
}

/// The caller of the returned `frame`, restored with `memory` (`restore_caller_in_lane`), resumes
/// after its call with `value` in the call's result register.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn resume_after_call_in_lane(
    frame: &ActivationView,
    memory: MemoryView,
    value: Value,
) -> Resumed {
    // SAFETY: the call record belongs to the caller's live view.
    let result = Register::from_raw(unsafe { (*frame.call()).a });
    resume_at_in_lane(
        frame,
        memory,
        following(frame.call()),
        Some((result, value)),
    )
}

/// The caller of the returned `frame`, restored with `memory`, resumes at the record `at` of
/// its view, its register `written.0` taking `written.1` first where one is named: the call's
/// result register (`staged::call_complete::write_call_result`), or a delegate's state register.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn resume_at_in_lane(
    frame: &ActivationView,
    memory: MemoryView,
    at: Ip,
    written: Option<(quench_runtime::bytecode::Register, Value)>,
) -> Resumed {
    if let Some((register, value)) = written {
        concrete_write_call_result(
            frame.caller_registers().0.expose_provenance() as u64,
            register,
            value,
        );
    }
    let view = Carried {
        memory,
        integers: quench_runtime::value::IntegerEncoding::TAG,
        acc: Slot::of(Value::UNDEFINED),
    };
    Resumed::At(frame.caller_registers(), at, view)
}

/// Whether the caller a returning call completes in turn with `value` returns from its frame
/// in the general loop instead: the frame itself, an activation whose promise's settlement
/// the general path makes (`settled_then_in_lane` reads the `then` it resolves with into
/// `then`), or a trap whose result the target's invariants refuse (`proxy_traps::trap_result_needs_general_path`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn caller_returns_in_frame(vm: &mut Vm, value: Value, then: &mut Value) -> bool {
    // The caller read where it is (no spill, one-frame-one-call.md F4).
    match vm.lane_stack.top_frame() {
        None => true,
        Some(caller) if caller.completion() == Some(Completion::SettlesPromise) => {
            match settled_then_in_lane(vm, value) {
                Some(read) => {
                    *then = read;
                    false
                }
                None => true,
            }
        }
        Some(caller) => proxy_traps::trap_result_needs_general_path(vm, caller.payload(), value),
    }
}

/// The `then` a settling activation completing with `value` resolves its promise with
/// (`Vm::plain_resolution_then`), read once; `None` where it settles the promise in its frame
/// instead: its resolution would read the value's `then` impurely or run a lifecycle hook,
/// either of which may run guest code. The frame's pending call resolves the promise as
/// `Vm::promise_resolve_value` does.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn settled_then_in_lane(vm: &mut Vm, value: Value) -> Option<Value> {
    if !concrete_settles_in_lane(vm.host.observes_promise_lifecycle()) {
        return None;
    }
    vm.plain_resolution_then(value)
}

/// The completion of a settling activation (`Completion::SettlesPromise`) whose caller the
/// lane restored, with `value` and the `then` `settled_then_in_lane` read from it: its promise,
/// `rooted`, which its side record carried (`SidePayload::Settles`), resolved with the value,
/// which its call yields.
#[inline(never)]
pub(crate) fn settle_promise_in_lane(
    cx: *mut LaneContext,
    value: Value,
    then: Value,
    rooted: Option<quench_runtime::tier_surface::RootId>,
) -> Value {
    let vm = unsafe { vm(cx) };
    // Only the `await` after the call reads an unrooted promise: a primitive fulfills it, and
    // awaiting a primitive takes the one job awaiting that fulfilled promise takes.
    if concrete_settles_without_promise(rooted.is_some(), vm.is_object_like(value)) {
        return value;
    }
    if rooted.is_none() {
        note_allocation(vm);
    }
    // An unrooted promise is made now (`Vm::settling_promise`); a rooted one is released.
    let promise = vm.settling_promise(rooted);
    // SAFETY: the context's program, the caller's, outlives the lane run.
    let code = unsafe { &*(*cx).code };
    let settled = vm
        .resolve_promise_with_then(code, promise, value, then)
        .is_ok();
    debug_assert!(settled, "a settling call's promise is a promise record");
    promise
}
