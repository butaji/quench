//! Shared callbacks and host jobs: calling a shared callback, draining shared jobs and releasing callback roots.

use super::super::async_hook_registry_shared_vm::{HookKind, emit_runtime};
use super::super::domain_trampoline::LEGACY_CALLBACK_ASYNC_ID;
use super::*;
use crate::modules::node_errors_shared_vm::{ErrorClass, throw_plain_coded};

/// What resolving a shared callback's optional slot decided: the call is finished, or it
/// proceeds on the resolved function (`None`: the callback's own function).
enum CallbackTarget {
    Finished(Result<(), String>),
    Call(Option<RootId>),
}

pub(super) fn call_shared_callback(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    callback: &crate::modules::shared_event_loop::SharedCallback,
) -> Result<(), String> {
    let resolved = match resolve_callback_target(runtime, program, callback)? {
        CallbackTarget::Finished(result) => return result,
        CallbackTarget::Call(resolved) => resolved,
    };
    let actual_callback = resolved.unwrap_or(callback.callback);
    let shared = runtime.host_mut().shared_state();
    let scope = callback.execution.as_ref().map(|execution| {
        super::super::async_hooks_shared_vm::enter_resource_context(
            &shared,
            execution.id,
            execution.resource,
        )
    });
    let called = emit_callback_hook(runtime, callback, HookKind::Before)
        .and_then(|()| invoke_callback(runtime, callback, actual_callback));
    let result = settle_callback_call(runtime, program, called);
    let result =
        result.and_then(
            |()| match emit_callback_hook(runtime, callback, HookKind::After) {
                Ok(()) => Ok(()),
                Err(error) => route_callback_failure(runtime, program, error),
            },
        );
    drop(scope);
    if let Some(root) = resolved {
        runtime.release_root(root);
    }
    result
}

/// Resolves the optional callback slot of a shared callback. An undefined slot finishes the
/// callback without calling it; a failing resolver routes its failure.
fn resolve_callback_target(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    callback: &crate::modules::shared_event_loop::SharedCallback,
) -> Result<CallbackTarget, String> {
    let Some(key) = callback
        .execution
        .as_ref()
        .and_then(|e| e.optional_callback)
    else {
        return Ok(CallbackTarget::Call(None));
    };
    let resolver = runtime
        .host_function(crate::host::shared_vm::operation!(
            "nativeOptionalCallbackSlot",
        ))
        .map_err(|e| e.to_string())?;
    let result = runtime.call_rooted(resolver, callback.receiver, &[key]);
    runtime.release_root(resolver);
    match result {
        Ok(value) => {
            if runtime
                .rooted_value(value)
                .is_some_and(|v| v.is_undefined())
            {
                runtime.release_root(value);
                return Ok(CallbackTarget::Finished(Ok(())));
            }
            Ok(CallbackTarget::Call(Some(value)))
        }
        Err(error) => Ok(CallbackTarget::Finished(route_callback_failure(
            runtime, program, error,
        ))),
    }
}

/// Emits one of the callback's async hooks, except for the legacy trampoline's execution.
fn emit_callback_hook(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    callback: &crate::modules::shared_event_loop::SharedCallback,
    kind: HookKind,
) -> Result<(), RootedError> {
    match &callback.execution {
        Some(execution) if execution.id != LEGACY_CALLBACK_ASYNC_ID => {
            emit_runtime(runtime, kind, execution.id)
        }
        Some(_) | None => Ok(()),
    }
}

/// Calls the callback's function: through the domain trampoline for the legacy execution,
/// directly otherwise.
fn invoke_callback(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    callback: &crate::modules::shared_event_loop::SharedCallback,
    actual_callback: RootId,
) -> Result<RootId, RootedError> {
    let legacy = callback
        .execution
        .as_ref()
        .is_some_and(|execution| execution.id == LEGACY_CALLBACK_ASYNC_ID);
    if !legacy {
        return runtime.call_rooted(actual_callback, callback.receiver, &callback.args);
    }
    let dispatch =
        runtime.host_function(crate::host::shared_vm::operation!("domainTrampolineCall"))?;
    let mut arguments = Vec::with_capacity(callback.args.len() + 1);
    arguments.push(actual_callback);
    arguments.extend_from_slice(&callback.args);
    let result = runtime.call_rooted(dispatch, callback.receiver, &arguments);
    runtime.release_root(dispatch);
    result
}

/// Releases a finished call's value, or records a failure's exception and routes it.
fn settle_callback_call(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    called: Result<RootId, RootedError>,
) -> Result<(), String> {
    match called {
        Ok(value) => {
            runtime.release_root(value);
            Ok(())
        }
        Err(mut error) => {
            if error.exception.is_none() {
                error.exception = error.error.thrown_value().map(|value| runtime.root(value));
            }
            // Node's uncaught handler observes the failing resource. Only
            // after that handler completes does the after hook/pop run.
            route_callback_failure(runtime, program, error)
        }
    }
}

pub(super) fn drain_shared_jobs(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    shared_state: &Rc<RefCell<crate::host::SharedNodeState>>,
) -> Result<(), String> {
    let process_control = shared_state.borrow().process_control.clone();
    loop {
        if drain_next_ticks(runtime, program, shared_state, &process_control)? {
            return Ok(());
        }
        run_host_jobs_with_uncaught(runtime, program)?;
        // An async callback can wrap the host's exit completion in a rejected
        // promise. Termination wins over further ticks/rejection notification;
        // dispatching that synthetic rejection would replace the requested code.
        if process_control.requested_exit_code().is_some() {
            return Ok(());
        }
        if shared_state.borrow().scheduler.has_shared_next_ticks() {
            continue;
        }
        dispatch_handled_rejections(runtime, program)?;
        let unhandled = runtime.take_promise_rejection_unhandled_events();
        if unhandled.is_empty() {
            return settle_idle_state(runtime, program);
        }
        dispatch_promise_rejection_batch(runtime, program, unhandled)?;
    }
}

/// Runs the next-tick queue until it is empty; `true` when termination was requested first.
fn drain_next_ticks(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    shared_state: &Rc<RefCell<crate::host::SharedNodeState>>,
    process_control: &crate::modules::process_state::ProcessControl,
) -> Result<bool, String> {
    loop {
        if process_control.requested_exit_code().is_some() {
            return Ok(true);
        }
        let callback = { shared_state.borrow_mut().scheduler.take_shared_next_tick() };
        let Some(callback) = callback else {
            return Ok(false);
        };
        runtime.with_native_stack_frame("process.processTicksAndRejections", |runtime| {
            invoke_async_callback(runtime, program, callback)
        })?;
    }
}

/// Dispatches handled-rejection events until none are queued.
fn dispatch_handled_rejections(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
) -> Result<(), String> {
    loop {
        let handled = runtime.take_promise_rejection_handled_events();
        if handled.is_empty() {
            return Ok(());
        }
        dispatch_promise_rejection_batch(runtime, program, handled)?;
    }
}

/// Once no work is queued: prunes the state that nothing pending can still reach.
fn settle_idle_state(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
) -> Result<(), String> {
    runtime.clear_kept_objects();
    prune_collected_resources(runtime, program)?;
    prune_promise_resources(runtime, program)
}

/// Releases the tables whose entries die only when the collector frees their host weak roots.
/// Those entries change only at a collection, so the prune runs once per collection epoch; a
/// drain between collections reads one epoch and does no table work.
fn prune_collected_resources(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
) -> Result<(), String> {
    let epoch = runtime.collection_epoch();
    let shared = runtime.host_mut().shared_state();
    // Recorded before the prunes run: a collection they trigger is pruned by the next drain.
    if !shared.borrow_mut().mark_collected_pruned(epoch) {
        return Ok(());
    }
    let hooks: Vec<_> = shared.borrow().armed_hooks().collect();
    for hooks in hooks {
        (hooks.prune)(runtime);
    }
    super::super::zlib_native_shared_vm::prune(runtime);
    super::super::fs_watch_shared_vm::prune(runtime);
    super::super::timers_shared_vm::prune(runtime);
    #[cfg(quench_icu)]
    super::super::icu_binding_shared_vm::prune(runtime);
    super::super::net_reference_shared_vm::prune(runtime);
    super::super::contextify_shared_vm::prune(runtime);
    super::super::serdes_shared_vm::prune(runtime)
        .map_err(|error| rooted_error_message(runtime, program, error))?;
    super::super::fs_stat_watch_shared_vm::prune(runtime);
    Ok(())
}

/// Prunes the promise resources once per collection epoch, when any are retained.
fn prune_promise_resources(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
) -> Result<(), String> {
    let epoch = runtime.collection_epoch();
    let prune_promises = {
        let shared = runtime.host_mut().shared_state();
        let state = shared.borrow();
        // The prune records the epoch it ran at.
        !state.async_hooks.promise_resources.is_empty()
            && state.async_hooks.promise_resources_pruned_epoch != epoch
    };
    if !prune_promises {
        return Ok(());
    }
    let prune = runtime
        .host_function(crate::host::shared_vm::operation!("asyncPromisePrune"))
        .map_err(|error| rooted_error_message(runtime, program, error))?;
    let result = runtime.call_rooted(prune, prune, &[]);
    runtime.release_root(prune);
    let result = result.map_err(|error| rooted_error_message(runtime, program, error))?;
    runtime.release_root(result);
    Ok(())
}

/// Event-loop source delivery through a host operation that runs one pending completion
/// per call and returns whether it delivered one. Each delivery runs as its own callback:
/// its microtasks drain and its exception routes as uncaught. `true` when any ran.
pub(crate) fn deliver_each(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    operation: quench_runtime::HostFunctionId,
) -> Result<bool, String> {
    let operation = runtime
        .host_function(operation)
        .map_err(|error| error.to_string())?;
    let receiver = runtime.root(quench_runtime::Value::UNDEFINED);
    let mut ran = false;
    let result = loop {
        let delivered = match runtime.call_rooted(operation, receiver, &[]) {
            Ok(result) => {
                let delivered = runtime
                    .rooted_value(result)
                    .and_then(quench_runtime::Value::as_bool)
                    == Some(true);
                runtime.release_root(result);
                if !delivered {
                    break Ok(ran);
                }
                run_host_jobs_with_uncaught(runtime, program)
            }
            Err(error) => route_callback_failure(runtime, program, error)
                .and_then(|()| run_host_jobs_with_uncaught(runtime, program)),
        };
        ran = true;
        if let Err(error) = delivered {
            break Err(error);
        }
    };
    runtime.release_root(operation);
    runtime.release_root(receiver);
    result
}

pub(crate) fn run_host_jobs_with_uncaught(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
) -> Result<(), String> {
    loop {
        let error = match runtime.run_host_jobs(program) {
            Ok(()) => return Ok(()),
            Err(error) => error,
        };
        let Some(value) = error.thrown_value() else {
            return Err(runtime.format_error(program, &error));
        };
        let exception = runtime.root(value);
        let mut failure = RootedError {
            error,
            exception: Some(exception),
        };
        route_uncaught_failure(runtime, program, exception, &mut failure)?;
    }
}

pub(in crate::modules) fn release_callback(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    callback: crate::modules::shared_event_loop::SharedCallback,
) {
    if let Some(execution) = callback.execution {
        if execution.lifetime == super::super::shared_event_loop::CallbackLifetime::Operation {
            super::super::async_hooks_shared_vm::complete_runtime_context(runtime, execution.id);
            super::super::native_async_wrap::detach(runtime, execution.id);
        }
        if let Some(key) = execution.optional_callback {
            runtime.release_root(key);
        }
        runtime.release_root(execution.resource);
    }
    release_callback_roots(runtime, callback.callback, callback.receiver, callback.args);
}

pub(super) fn release_callback_roots(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    callback: RootId,
    receiver: RootId,
    args: Vec<RootId>,
) {
    runtime.release_root(callback);
    runtime.release_root(receiver);
    for argument in args {
        runtime.release_root(argument);
    }
}

pub(super) fn shared_process_root(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
) -> Option<RootId> {
    runtime.host_mut().shared_state().borrow().process.module
}

pub(super) fn set_shared_property(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    object: RootId,
    name: &str,
    value: quench_runtime::Value,
) -> Result<(), String> {
    let key = runtime.string_rooted(name);
    let value = runtime.root(value);
    let updated = runtime.set_property_rooted(object, key, value, object);
    runtime.release_root(key);
    runtime.release_root(value);
    match updated {
        Ok(true) => Ok(()),
        Ok(false) => Err(format!("cannot update process.{name}")),
        Err(error) => {
            let message = runtime.format_error(program, &error.error);
            if let Some(exception) = error.exception {
                runtime.release_root(exception);
            }
            Err(message)
        }
    }
}

pub(super) fn invalid_callback(
    context: &mut NativeContext<'_>,
    received: &str,
) -> Result<RootId, RootedError> {
    Err(throw_plain_coded(
        context,
        ErrorClass::TypeError,
        crate::modules::codes::INVALID_ARG_TYPE,
        &format!("The \"callback\" argument must be of type function. Received {received}"),
    ))
}

pub(super) fn received_type(
    context: &mut NativeContext<'_>,
    root: RootId,
) -> Result<String, RootedError> {
    let value = context
        .rooted_value(root)
        .ok_or_else(|| RootedError::host("invalid process callback root"))?;
    if value.is_undefined() {
        return Ok("undefined".to_owned());
    }
    if value.is_null() {
        return Ok("null".to_owned());
    }
    if let Some(boolean) = value.as_bool() {
        return Ok(format!("type boolean ({boolean})"));
    }
    if let Some(number) = value.as_number() {
        return Ok(format!("type number ({number})"));
    }
    if context.is_callable_rooted(root)? {
        return Ok("function ".to_owned());
    }
    if is_array(context, root)? {
        return Ok("an instance of Array".to_owned());
    }
    Ok("an instance of Object".to_owned())
}
