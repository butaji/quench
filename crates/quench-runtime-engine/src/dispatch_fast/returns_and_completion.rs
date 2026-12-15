//! dispatch_fast: returns and completion.
#![allow(unused_imports)]
use super::*;

/// The return of the record of form `LEAF` with `value` as one op, making no call
/// (`call_return::step_return_one_op_of`), from the running plain frame's `window`. `None`,
/// which changes nothing, for any other, which the past-op completion decides.
#[inline(always)]
pub(super) fn lane_return_one_op<const LEAF: u8>(
    cx: *mut LaneContext,
    window: Registers,
    value: Value,
) -> Option<(Registers, Ip)> {
    quench_runtime::staged::call_return::step_return_one_op_of(
        &mut LaneScriptReturn::<LEAF> { cx, window },
        value,
    )
}

/// The completion `return_from_in_lane` expects of the activation it returns from.
#[inline(always)]
pub(super) const fn returning_completion(
    crosses: bool,
    constructs: bool,
    settles: bool,
) -> Completion {
    if crosses {
        Completion::Cross
    } else if constructs {
        Completion::Constructs
    } else if settles {
        Completion::SettlesPromise
    } else {
        Completion::Plain
    }
}

/// Whether `top` is a derived class constructor's activation of a construction (`new`, or a parent a
/// `super(...)` of the lane runs). Its return applies the derived rules (`Vm::derived_construct_value`) in the
/// lane (`derived_return_completes`).
#[inline(always)]
pub(super) fn is_derived_construct(cx: *mut LaneContext, top: &ActivationView) -> bool {
    let constructs = top
        .completion()
        .is_some_and(|completion| completion.constructs());
    // SAFETY: the context's program is the running one, which outlives the lane run.
    constructs
        && unsafe { &*(*cx).code }
            .function(top.function() as usize)
            .kind
            .derived()
}

/// Whether the derived rules (`Vm::derived_construct_value`) complete a derived constructor's return of `value`
/// in the lane: an object, or `undefined` over the `this` its `super(...)` bound. Any other return, which throws,
/// takes the general path.
#[inline(always)]
pub(super) fn derived_return_completes(cx: *mut LaneContext, vm: &Vm, value: Value) -> bool {
    // The returning window's `this` context word.
    let this = unsafe { (*cx).registers }.this();
    vm.derived_construct_completes(value, this)
}

/// `call_return::step_activation_return_of` of the innermost activation, a script one whose call keeps its
/// result: of the caller's program (`Plain`), or, where `CROSSES`, of another (`Cross`), or, where `CONSTRUCTS`, a
/// `new` (`Constructs`), or, where `SETTLES`, a settling async call (`SettlesPromise`). `INTO_BODY` admits a
/// returning call too.
#[inline(always)]
pub(super) fn return_from_in_lane<
    const CROSSES: bool,
    const INTO_BODY: bool,
    const CONSTRUCTS: bool,
    const SETTLES: bool,
>(
    cx: *mut LaneContext,
    mut value: Value,
) -> Option<(Registers, Ip)> {
    debug_assert!(unsafe { (*cx).leaf.call }.is_null(), "a leaf's own returns complete it");
    let vm = unsafe { vm(cx) };
    let then = resolution_then::<SETTLES>(vm, value)?;
    // The innermost read where it is: a header with its side record or a record (no spill: one-frame-one-call.md F4).
    let top = vm.lane_stack.top_frame()?;
    let completion = top.completion();
    if completion != Some(returning_completion(CROSSES, CONSTRUCTS, SETTLES))
        || (CONSTRUCTS
            && is_derived_construct(cx, &top)
            && !derived_return_completes(cx, vm, value))
    {
        return None;
    }
    value = constructed_return::<CONSTRUCTS>(cx, vm, value);
    // SAFETY: the call record belongs to the caller's live view.
    let destination = unsafe { (*top.call()).a };
    if !INTO_BODY && quench_runtime::vm::engine_types::returns_from_frame_bits(destination) {
        return chain_return_fallback::<CROSSES, CONSTRUCTS, SETTLES>(cx, value);
    }
    let (caller_registers, next) = pop_returning_frame::<CROSSES>(cx, top);
    if SETTLES {
        value = settle_promise_in_lane(cx, value, then, top.payload().settles());
    }
    caller_registers.set(quench_runtime::bytecode::Register::from_raw(destination & quench_runtime::bytecode::REGISTER_MASK), value);
    Some((caller_registers, next))
}

/// The chained return of [`return_from_in_lane`], out of line: a return whose destination leaves the lane's
/// frame takes this path, so the inlined completion stays the hit test alone.
#[cold]
#[inline(never)]
fn chain_return_fallback<const CROSSES: bool, const CONSTRUCTS: bool, const SETTLES: bool>(
    cx: *mut LaneContext,
    value: Value,
) -> Option<(Registers, Ip)> {
    chain_return::<CROSSES, CONSTRUCTS, SETTLES>(cx, value)
}

/// The `then` a settling return's resolution reads (`settled_then_in_lane`): `undefined` for a return that settles
/// nothing, and `None` where the resolution would observe the value.
#[inline]
fn resolution_then<const SETTLES: bool>(vm: &mut Vm, value: Value) -> Option<Value> {
    if SETTLES {
        settled_then_in_lane(vm, value)
    } else {
        Some(Value::UNDEFINED)
    }
}

/// The value a construction yields where `CONSTRUCTS` (`call_construct::concrete_complete_construct`): the receiver is
/// the returning window's `this` context word, read only for a non-object.
#[inline]
pub(super) fn constructed_return<const CONSTRUCTS: bool>(
    cx: *mut LaneContext,
    vm: &mut Vm,
    value: Value,
) -> Value {
    if !CONSTRUCTS {
        return value;
    }
    let window = unsafe { (*cx).registers }.0 as u64;
    Value::from_bits(
        quench_runtime::staged::call_construct::concrete_complete_construct(
            window,
            value.to_bits(),
            vm.is_object_like(value),
        ),
    )
}

/// The chain return of `return_from_in_lane` (`return_chain_in_lane`), which only a plain return admits.
#[inline]
fn chain_return<const CROSSES: bool, const CONSTRUCTS: bool, const SETTLES: bool>(
    cx: *mut LaneContext,
    value: Value,
) -> Option<(Registers, Ip)> {
    if CROSSES || CONSTRUCTS || SETTLES {
        return None;
    }
    return_chain_in_lane(cx, value)
}

/// Pops the returning activation `top`, whose caller resumes after its call: the window is released and the caller's
/// lane words are restored, entering the caller's program first where `CROSSES`. Returns the caller's registers and
/// the resume point after the call.
#[inline]
fn pop_returning_frame<const CROSSES: bool>(
    cx: *mut LaneContext,
    top: ActivationView,
) -> (Registers, Ip) {
    let vm = unsafe { vm(cx) };
    let stack: &mut LaneStack = &mut vm.lane_stack;
    let call = top.call();
    let (caller_registers, caller_base) = (top.caller_registers(), top.caller_base());
    let window = top.window_word();
    let caller_program = top.caller_program();
    // SAFETY: a script activation holds no drop glue and no Wasm storage
    // (`Activation::frame_storage_bytes`); the values hold no drop glue.
    unsafe {
        stack.discard_top_frame();
        stack.values.release_window(window);
    }
    // A return from inside a `with` leaves its scope without an exit.
    stack.drop_with_objects_from(stack.activation_count());
    // The caller's memory view reads its program's records (`MemoryView::script`), which an
    // activation of the caller's own JavaScript program left in place.
    if CROSSES {
        enter_program_in_lane(cx, caller_program);
        unsafe { (*cx).memory = MemoryView::script(cx) };
    }
    debug_assert!(
        unsafe { (*cx).memory.bytes } == cx.cast::<u8>(),
        "a JavaScript run carries its context"
    );
    unsafe {
        (*cx).registers = caller_registers;
        (*cx).base = caller_base;
    }
    (caller_registers, following(call))
}

/// `call_return::step_activation_return_of` of a plain activation that returns the completion of its call, and
/// whose callers do in turn (`return f(...)`), down to the plain activation whose call takes
/// `value`: that activation's caller resumes with it, as the run's completion one activation
/// at a time (`call_return::step_returning_chain_of`) makes it. `None`, which changes nothing, for a run
/// another completion ends; the general completions take it.
#[inline(always)]
pub(super) fn return_chain_in_lane(cx: *mut LaneContext, value: Value) -> Option<(Registers, Ip)> {
    let vm = unsafe { vm(cx) };
    let stack: &mut LaneStack = &mut vm.lane_stack;
    // The run walked where its frames are, headers with their side records, then records: no
    // spill and no record built (one-frame-one-call.md F4).
    let (outer, destination, above) = chain_outer_frame(stack)?;
    let call = outer.call();
    let (caller_registers, caller_base) = (outer.caller_registers(), outer.caller_base());
    let window = outer.window_word();
    let index = stack.activation_count() - 1 - above;
    stack.drop_owned_from(index + 1);
    // SAFETY: script activations hold no drop glue or Wasm storage; the values hold no drop
    // glue. The frames from the outer one in go where they are.
    unsafe {
        for _ in 0..=above {
            stack.discard_top_frame();
        }
        stack.values.release_window(window);
        (*cx).registers = caller_registers;
        (*cx).base = caller_base;
    }
    caller_registers.set(quench_runtime::bytecode::Register::from_raw(destination & quench_runtime::bytecode::REGISTER_MASK), value);
    Some((caller_registers, following(call)))
}

/// The frame whose call takes the value of a return chain: the innermost's callers that return their callee's
/// completion, down to the first whose call keeps it, with the number of frames above it.
#[inline]
fn chain_outer_frame(stack: &LaneStack) -> Option<(ActivationView, u16, usize)> {
    let mut frames = stack.frames_innermost();
    // The innermost returns its call's completion, which the caller of `return_from_in_lane` proved.
    let innermost = frames.next()?;
    debug_assert!(innermost.completion() == Some(Completion::Plain));
    let mut above = 1;
    loop {
        let frame = frames.next()?;
        if frame.completion() != Some(Completion::Plain) {
            return None;
        }
        // SAFETY: the call record belongs to the caller's live view.
        let destination = unsafe { (*frame.call()).a };
        if !quench_runtime::vm::engine_types::returns_from_frame_bits(destination) {
            return Some((frame, destination, above));
        }
        above += 1;
    }
}

/// Completes the innermost lane activation with `value`, which its record at `ip` returns: its caller resumes after
/// the call, or completes in turn for a returning call. `None` when no activation runs: the running function is a VM frame.
#[inline(always)]
pub(super) fn complete_activation_in_lane(
    cx: *mut LaneContext,
    ip: Ip,
    value: Value,
) -> Option<Resumed> {
    if let Some(resumed) = quench_runtime::staged::call_return::step_returning_chain_of(
        &mut completions::LaneChain { cx },
        value,
    ) {
        return Some(resumed);
    }
    complete_unchained_in_lane(cx, ip, value)
}

/// `complete_activation_in_lane` of an innermost activation no returning chain completes: one whose completion is
/// flagged (`call_return::ChainCompletion::Flagged`), which the chain's walk declines at its first frame.
#[inline(always)]
pub(super) fn complete_unchained_in_lane(
    cx: *mut LaneContext,
    ip: Ip,
    value: Value,
) -> Option<Resumed> {
    let vm = unsafe { vm(cx) };
    let top = vm.lane_stack.top_frame()?;
    let completion = top.completion();
    let then = match innermost_then(cx, vm, ip, &top, completion, value) {
        Ok(then) => then,
        Err(resumed) => return Some(resumed),
    };
    let frame = vm.lane_stack.pop_activation()?;
    complete_caller_chain(cx, vm, frame, then, value)
}

/// Resumes the caller of each popped activation with `value` until one returns to a caller that continues after its
/// call, or a returning call hands its completion to the frame in the general loop.
#[cold]
#[inline(never)]
fn complete_caller_chain(
    cx: *mut LaneContext,
    vm: &mut Vm,
    mut frame: ActivationView,
    mut then: Value,
    mut value: Value,
) -> Option<Resumed> {
    loop {
        let (caller_memory, this) = restore_caller_in_lane(cx, &frame);
        value = match frame_result(cx, vm, &frame, this, caller_memory, value, then) {
            Ok(value) => value,
            Err(resumed) => return Some(resumed),
        };
        // SAFETY: the call record belongs to the caller's live view.
        if !unsafe { (*frame.call()).returns_from_frame() } {
            return Some(resume_after_call_in_lane(&frame, caller_memory, value));
        }
        // The call returns its callee's completion: its caller completes in turn, an activation here or the frame
        // in the general loop, which the exit hands it to.
        if caller_returns_in_frame(vm, value, &mut then) {
            return Some(Resumed::Exit(frame_return(vm, frame.call(), value)));
        }
        frame = vm
            .lane_stack
            .pop_activation()
            .expect("the caller activation is the innermost");
    }
}

/// The `then` of the innermost activation, which its completion's exit makes first: the return of a JavaScript
/// import's callee (`ToWasm`), a trap result that needs the general path, and a settling activation's resolution
/// (`settled_then_in_lane`), which observes the value and returns it from the frame instead.
#[inline]
fn innermost_then(
    cx: *mut LaneContext,
    vm: &mut Vm,
    ip: Ip,
    top: &ActivationView,
    completion: Option<Completion>,
    value: Value,
) -> Result<Value, Resumed> {
    if completion == Some(Completion::ToWasm) {
        return Err(lane_complete_to_wasm(cx, ip, value));
    }
    if is_derived_construct(cx, top) {
        return Err(Resumed::Exit(frame_return(vm, ip, value)));
    }
    if proxy_traps::trap_result_needs_general_path(vm, top.payload(), value) {
        return Err(Resumed::Exit(frame_return(vm, ip, value)));
    }
    if completion != Some(Completion::SettlesPromise) {
        return Ok(Value::UNDEFINED);
    }
    match settled_then_in_lane(vm, value) {
        Some(then) => Ok(then),
        None => Err(Resumed::Exit(frame_return(vm, ip, value))),
    }
}

/// The value a popped frame hands its caller (`Ok`), or the resumption that ends the run instead (`Err`).
#[inline]
fn frame_result(
    cx: *mut LaneContext,
    vm: &mut Vm,
    frame: &ActivationView,
    this: Value,
    caller_memory: MemoryView,
    value: Value,
    then: Value,
) -> Result<Value, Resumed> {
    let Some(completion) = frame.completion() else {
        return Ok(export_frame_value(cx, vm, frame, value));
    };
    if let Some(ended) = native_completion_resumption(cx, frame, completion, caller_memory, value) {
        return Err(ended);
    }
    Ok(completed_frame_value(
        cx, vm, frame, completion, this, value, then,
    ))
}

/// The resumption a native's completion ends the run with (a callback's end, an array step, a generator's return, a
/// request's), whatever the native's own call record is. `None` for any other completion.
#[inline]
fn native_completion_resumption(
    cx: *mut LaneContext,
    frame: &ActivationView,
    completion: Completion,
    caller_memory: MemoryView,
    value: Value,
) -> Option<Resumed> {
    if let Some(ended) = body_calls::ends_run(cx, frame, completion, value) {
        return Some(ended);
    }
    if completion == Completion::ArrayStep {
        return Some(step_array_iteration_in_lane(cx, frame, value));
    }
    if completion.is_generator() {
        return Some(generator_returned_in_lane(cx, frame, caller_memory, value));
    }
    if completion == Completion::AsyncRequest {
        return Some(async_requests::request_returned_in_lane(
            cx,
            frame,
            caller_memory,
            value,
        ));
    }
    None
}

/// The value a script frame's completion hands its caller: the caller's program entered where it differs, the
/// completed value, and a settling call's resolution.
#[inline]
fn completed_frame_value(
    cx: *mut LaneContext,
    vm: &mut Vm,
    frame: &ActivationView,
    completion: Completion,
    this: Value,
    mut value: Value,
    then: Value,
) -> Value {
    // [[Construct]] of an ordinary constructor yields its returned object, otherwise the receiver it allocated. A
    // trap of another program (`AccessorCall::trap_target`) completes as a trap and leaves its program the same way.
    if completion.crosses() || frame.caller_program() != unsafe { (*cx).program } {
        enter_program_in_lane(cx, frame.caller_program());
    }
    value = setters::completed_value(vm, frame, completion, this, value);
    if completion == Completion::Forwarder {
        value = Value::from_bits(
            quench_runtime::staged::call_construct::concrete_forwarder_value(
                value.to_bits(),
                this.to_bits(),
            ),
        );
    }
    if completion == Completion::SettlesPromise {
        value = settle_promise_in_lane(cx, value, then, frame.payload().settles());
    }
    value
}

/// The value a frame without a completion hands its caller: the export's result, which its caller's program runs
/// again as the run's JavaScript (`export_result`), else the value as it is.
#[inline]
fn export_frame_value(
    cx: *mut LaneContext,
    vm: &mut Vm,
    frame: &ActivationView,
    value: Value,
) -> Value {
    let Some(result) = frame.export_result() else {
        return value;
    };
    enter_program_in_lane(cx, frame.caller_program());
    unsafe {
        (*cx).inline_calls = false;
        set_hosts_script_calls_in_lane(cx, true);
        (*cx).instance = Value::DELETED;
    }
    vm.wasm_export_result(value, result)
}

/// The return of a JavaScript import's callee (`Completion::ToWasm`) (`step_import_return_of`).
#[inline(never)]
pub(super) fn lane_complete_to_wasm(cx: *mut LaneContext, ip: Ip, value: Value) -> Resumed {
    quench_runtime::staged::wasm_activation::step_import_return_of(
        LaneReturn::live(cx),
        ip,
        value,
    )
}

/// The return of a Wasm activation whose call keeps its result (`step_wasm_return_of`), else `None`.
#[inline(always)]
pub(super) fn lane_complete_wasm_activation(cx: *mut LaneContext, value: Value) -> Option<Resumed> {
    quench_runtime::staged::wasm_activation::step_wasm_return_of(
        LaneReturn::live(cx),
        value,
    )
}

/// The cached read of a single-base returning `GetField` of `KIND` (`RETURNING_FIELD_OWN`,
/// `_POLYMORPHIC`, `_HOLDER`, `_INHERITED`) at `cache`: a hit, which runs no guest code.
#[inline(always)]
pub(super) fn returning_field_hit<const KIND: u8>(
    vm: &mut Vm,
    code: &ResidualProgram,
    object: Value,
    cache: u16,
) -> Option<Value> {
    match KIND {
        RETURNING_FIELD_OWN => vm.primary_own_field_hit(code, object, cache),
        RETURNING_FIELD_POLYMORPHIC => vm.inline_polymorphic_field_hit(code, object, cache),
        RETURNING_FIELD_HOLDER => vm.primary_holder_field_hit(code, object, cache),
        _ => vm.inherited_field_hit(code, object, cache),
    }
}
