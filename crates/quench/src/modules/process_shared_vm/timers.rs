//! Timers, immediates and `process.nextTick`: the timer and check phases and their callbacks.

use super::*;
use crate::modules::js::node_state;

/// The timers phase: every timer due when it begins, in due order; whether any ran.
pub(super) fn run_due_timers(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    shared_state: &Rc<RefCell<crate::host::SharedNodeState>>,
) -> Result<bool, String> {
    let now = quench_runtime::clock::instant_now();
    let mut ran = false;
    while has_referenced_shared_work(shared_state) {
        let due = shared_state
            .borrow_mut()
            .scheduler
            .take_due_shared_timer(now);
        let Some(timer) = due else { break };
        ran = true;
        run_timer(runtime, program, shared_state, timer)?;
        drain_shared_jobs(runtime, program, shared_state)?;
    }
    Ok(ran)
}

/// One due timer: its callback, then its rescheduling or release.
fn run_timer(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    shared_state: &Rc<RefCell<crate::host::SharedNodeState>>,
    mut timer: crate::modules::shared_event_loop::SharedTimer,
) -> Result<(), String> {
    let _span = crate::modules::trace_state::EnvironmentSpan::enter(shared_state, "RunTimers");
    let api = shared_state
        .borrow()
        .apis
        .timer_handle_api
        .expect("queued timer handle API");
    let (primitive_id, callback_result) = invoke_timer(runtime, program, api, &timer);
    let callback_result = refresh_timer_interval(
        runtime,
        program,
        shared_state,
        api,
        &mut timer,
        callback_result,
    );
    if callback_result.is_err() {
        shared_state
            .borrow_mut()
            .scheduler
            .cancel_shared_timer(timer.id);
    }
    let settled = complete_timer(runtime, api, shared_state, timer, primitive_id);
    if let Err(error) = settled {
        route_callback_failure(runtime, program, error)?;
    }
    callback_result
}

fn complete_timer(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    api: crate::modules::timers_shared_vm::TimerHandleApi,
    shared_state: &Rc<RefCell<crate::host::SharedNodeState>>,
    timer: crate::modules::shared_event_loop::SharedTimer,
    primitive_id: Option<RootId>,
) -> Result<(), RootedError> {
    let released = shared_state
        .borrow_mut()
        .scheduler
        .complete_shared_timer(timer, quench_runtime::clock::instant_now());
    let settled = released.map_or(Ok(()), |callback| {
        destroy_released_timer(runtime, api, callback, primitive_id)
    });
    if let Some(id) = primitive_id {
        runtime.release_root(id);
    }
    settled
}

fn invoke_timer(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    api: crate::modules::timers_shared_vm::TimerHandleApi,
    timer: &crate::modules::shared_event_loop::SharedTimer,
) -> (Option<RootId>, Result<(), String>) {
    match runtime.get_property_rooted(timer.callback.receiver, api.async_id_key) {
        Ok(id) => (
            Some(id),
            invoke_timer_callback(runtime, program, &timer.callback),
        ),
        Err(error) => (None, route_callback_failure(runtime, program, error)),
    }
}

/// Asks the timer's repeat-delay hook for its next interval. A failing hook cancels the
/// timer and its failure replaces the callback result.
fn refresh_timer_interval(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    shared_state: &Rc<RefCell<crate::host::SharedNodeState>>,
    api: crate::modules::timers_shared_vm::TimerHandleApi,
    timer: &mut crate::modules::shared_event_loop::SharedTimer,
    callback_result: Result<(), String>,
) -> Result<(), String> {
    let repeated = runtime.call_rooted(api.repeat_delay, timer.callback.receiver, &[]);
    match repeated {
        Ok(repeated) => {
            timer.interval = runtime
                .rooted_value(repeated)
                .and_then(|value| value.as_number())
                .map(|value| std::time::Duration::from_millis(value.max(0.0).trunc() as u64));
            runtime.release_root(repeated);
            callback_result
        }
        Err(error) => {
            let failure = route_callback_failure(runtime, program, error);
            shared_state
                .borrow_mut()
                .scheduler
                .cancel_shared_timer(timer.id);
            failure
        }
    }
}

/// A released timer's teardown: its handle is marked destroyed, its primitive cleanup runs,
/// and its callback is released.
fn destroy_released_timer(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    api: crate::modules::timers_shared_vm::TimerHandleApi,
    callback: crate::modules::shared_event_loop::SharedCallback,
    primitive_id: Option<RootId>,
) -> Result<(), RootedError> {
    let settled = mark_timer_destroyed(runtime, callback.receiver).and_then(|()| {
        let undefined = runtime.root(Value::UNDEFINED);
        let args = [callback.receiver, primitive_id.unwrap_or(undefined)];
        let args = if primitive_id.is_some() {
            &args[..]
        } else {
            &args[..1]
        };
        let result = runtime.call_rooted(api.primitive_cleanup, undefined, args);
        runtime.release_root(undefined);
        result.map(|result| {
            runtime.release_root(result);
        })
    });
    release_callback(runtime, callback);
    settled
}

/// The check phase: the immediates queued before it began; whether any ran.
pub(super) fn run_check_phase(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    shared_state: &Rc<RefCell<crate::host::SharedNodeState>>,
) -> Result<bool, String> {
    let Some(cutoff) = shared_state.borrow().scheduler.shared_immediate_cutoff() else {
        return Ok(false);
    };
    let _check_span =
        crate::modules::trace_state::EnvironmentSpan::enter(shared_state, "CheckImmediate");
    let mut ran_immediate = run_native_immediates(runtime, program, shared_state, cutoff)?;
    let cutoff = shared_state
        .borrow()
        .scheduler
        .shared_immediate_cutoff()
        .unwrap_or(cutoff);
    loop {
        let immediate = shared_state
            .borrow_mut()
            .scheduler
            .take_shared_immediate_through(cutoff);
        let Some(immediate) = immediate else { break };
        ran_immediate = true;
        run_shared_immediate(runtime, program, shared_state, immediate)?;
    }
    Ok(ran_immediate
        || shared_state
            .borrow()
            .scheduler
            .has_runnable_shared_immediates())
}

/// One queued immediate: its reference is settled, its callback runs, and the jobs it queued
/// drain. A failure releases the immediates still pending before the error is returned.
fn run_shared_immediate(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    shared_state: &Rc<RefCell<crate::host::SharedNodeState>>,
    immediate: crate::modules::shared_event_loop::SharedImmediate,
) -> Result<(), String> {
    if let Err(error) = settle_immediate_reference(
        runtime,
        program,
        shared_state,
        immediate.owner,
        immediate.callback.receiver,
    ) {
        release_callback(runtime, immediate.callback);
        release_pending_shared_immediates(runtime, shared_state);
        return Err(error);
    }
    let invoked = invoke_async_callback(runtime, program, immediate.callback);
    let drained = invoked.and_then(|()| drain_shared_jobs(runtime, program, shared_state));
    if let Err(error) = drained {
        release_pending_shared_immediates(runtime, shared_state);
        return Err(error);
    }
    Ok(())
}

/// The host immediates queued through `cutoff`; whether any but a worker poll ran.
fn run_native_immediates(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    state: &Rc<RefCell<crate::host::SharedNodeState>>,
    cutoff: u64,
) -> Result<bool, String> {
    let _span =
        crate::modules::trace_state::EnvironmentSpan::enter(state, "RunAndClearNativeImmediates");
    let mut ran = false;
    loop {
        let immediate = state
            .borrow_mut()
            .scheduler
            .take_shared_native_immediate_through(cutoff);
        let Some(immediate) = immediate else {
            return Ok(ran);
        };
        ran |= immediate.owner != crate::modules::shared_event_loop::SharedImmediateOwner::Worker;
        if let Err(error) = invoke_async_callback(runtime, program, immediate.callback)
            .and_then(|()| drain_shared_jobs(runtime, program, state))
        {
            release_pending_shared_immediates(runtime, state);
            return Err(error);
        }
    }
}

fn mark_timer_destroyed(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    handle: RootId,
) -> Result<(), RootedError> {
    let key = runtime.string_rooted(crate::modules::timers_shared_vm::TIMER_DESTROYED);
    let destroyed = runtime.root(Value::TRUE);
    let result = runtime.set_property_rooted(handle, key, destroyed, handle);
    runtime.release_root(key);
    runtime.release_root(destroyed);
    result.map(|_| ())
}

fn settle_immediate_reference(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    shared_state: &Rc<RefCell<crate::host::SharedNodeState>>,
    owner: crate::modules::shared_event_loop::SharedImmediateOwner,
    handle: RootId,
) -> Result<(), String> {
    match owner {
        crate::modules::shared_event_loop::SharedImmediateOwner::Host
        | crate::modules::shared_event_loop::SharedImmediateOwner::Worker => Ok(()),
        crate::modules::shared_event_loop::SharedImmediateOwner::Guest => {
            settle_guest_immediate(runtime, program, shared_state, handle)
        }
    }
}

/// Destroys a guest-owned Immediate handle and settles its `refed` property to null, releasing
/// the shared ref it held.
fn settle_guest_immediate(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    shared_state: &Rc<RefCell<crate::host::SharedNodeState>>,
    handle: RootId,
) -> Result<(), String> {
    mark_timer_destroyed(runtime, handle)
        .map_err(|error| runtime.format_error(program, &error.error))?;
    let refed_key = shared_state
        .borrow()
        .apis
        .timer_handle_api
        .map(|api| api.refed_key)
        .ok_or_else(|| "shared Immediate handle state is unavailable".to_owned())?;
    let refed = runtime
        .get_property_rooted(handle, refed_key)
        .map_err(|error| runtime.format_error(program, &error.error))?;
    let was_refed = runtime.truthy_rooted(refed);
    runtime.release_root(refed);
    if was_refed.map_err(|error| runtime.format_error(program, &error))? {
        shared_state
            .borrow_mut()
            .scheduler
            .transition_shared_immediate_ref(false);
    }
    let settled = runtime.root(Value::NULL);
    let result = runtime.set_property_rooted(handle, refed_key, settled, handle);
    runtime.release_root(settled);
    match result {
        Ok(true) => Ok(()),
        Ok(false) => Err("cannot settle Immediate reference state".to_owned()),
        Err(error) => Err(runtime.format_error(program, &error.error)),
    }
}

fn release_pending_shared_immediates(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    shared_state: &Rc<RefCell<crate::host::SharedNodeState>>,
) {
    let immediates = shared_state
        .borrow_mut()
        .scheduler
        .take_all_shared_immediates();
    for immediate in immediates {
        release_callback(runtime, immediate.callback);
    }
}

pub(super) fn release_unreferenced_shared_callbacks(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    shared_state: &Rc<RefCell<crate::host::SharedNodeState>>,
) {
    let callbacks = {
        let mut host = shared_state.borrow_mut();
        let immediates = host.scheduler.discard_unreferenced_shared_immediates();
        let timers = host.scheduler.discard_unreferenced_shared_timers();
        immediates.into_iter().chain(timers).collect::<Vec<_>>()
    };
    for callback in callbacks {
        release_callback(runtime, callback);
    }
}

fn invoke_timer_callback(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    callback: &crate::modules::shared_event_loop::SharedCallback,
) -> Result<(), String> {
    runtime
        .host_mut()
        .shared_state()
        .borrow()
        .process_control
        .record_event_loop_iteration();
    call_shared_callback(runtime, program, callback)
}

pub(in crate::modules) fn invoke_async_callback(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    callback: crate::modules::shared_event_loop::SharedCallback,
) -> Result<(), String> {
    runtime
        .host_mut()
        .shared_state()
        .borrow()
        .process_control
        .record_event_loop_iteration();
    let result = call_shared_callback(runtime, program, &callback);
    release_callback(runtime, callback);
    result
}

pub(crate) fn next_tick(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let state = node_state(context);
    let Some(callback) = args.first().copied() else {
        return invalid_callback(context, "undefined");
    };
    if !context.is_callable_rooted(callback)? {
        let received = received_type(context, callback)?;
        return invalid_callback(context, &received);
    }
    if state.borrow().scheduler.shared_is_exiting() {
        return Ok(context.undefined());
    }

    let undefined = context.undefined();
    super::super::shared_event_loop::queue_next_tick(context, callback, undefined, &args[1..])?;
    Ok(context.undefined())
}
