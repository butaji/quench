//! Exit: `process.exitCode`, `process.exit`, the `exit` event and the environment's cleanup after it.

use super::*;
use crate::modules::js::node_state;

pub(super) fn install_exit_code(
    context: &mut NativeContext<'_>,
    process: RootId,
) -> Result<(), RootedError> {
    let getter = context.host_function(crate::host::shared_vm::operation!("processExitCodeGet"))?;
    let setter = context.host_function(crate::host::shared_vm::operation!("processExitCodeSet"))?;
    let descriptor = context.object_rooted()?;
    install(context, descriptor, "get", getter)?;
    install(context, descriptor, "set", setter)?;
    let enumerable = context.boolean(true);
    install(context, descriptor, "enumerable", enumerable)?;
    let configurable = context.boolean(false);
    install(context, descriptor, "configurable", configurable)?;

    let global = context.global_root()?;
    let object_key = context.string_rooted("Object");
    let object = context.get_property_rooted(global, object_key)?;
    let define_key = context.string_rooted("defineProperty");
    let define = context.get_property_rooted(object, define_key)?;
    let property = context.string_rooted("exitCode");
    context.call_rooted(define, object, &[process, property, descriptor])?;
    Ok(())
}

pub(crate) fn exit_code_get(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let code = node_state(context).borrow().process_control.exit_code();
    let value = match code {
        Some(code) => context.number(code as f64),
        None => context.undefined(),
    };
    Ok(value)
}

fn clear_exit_code(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    node_state(context)
        .borrow()
        .process_control
        .set_exit_code(None);
    Ok(context.undefined())
}

/// The numeric value a `process.exitCode` assignment coerces to, or `None` when
/// the value is not a number or a non-empty numeric string.
fn exit_code_number(
    context: &mut NativeContext<'_>,
    value_root: RootId,
    value: Value,
) -> Result<Option<f64>, RootedError> {
    if let Some(number) = value.as_number() {
        return Ok(Some(number));
    }
    let Some(string) = context.string_text(value_root)? else {
        return Ok(None);
    };
    if string.is_empty() {
        return Ok(None);
    }
    let number = context.to_number(value_root)?;
    Ok((!number.is_nan()).then_some(number))
}

pub(crate) fn exit_code_set(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let Some(value_root) = args.first().copied() else {
        return clear_exit_code(context);
    };
    let value = context
        .rooted_value(value_root)
        .ok_or_else(|| RootedError::host("invalid process.exitCode value root"))?;
    if value.is_undefined() || value.is_null() {
        return clear_exit_code(context);
    }
    let Some(number) = exit_code_number(context, value_root, value)? else {
        return invalid_exit_code_type(context, value_root);
    };
    if !number.is_finite() || number.fract() != 0.0 || number.abs() > MAX_SAFE_EXIT_CODE {
        return exit_code_range_error(context, number);
    }
    node_state(context)
        .borrow()
        .process_control
        .set_exit_code(Some(number as i64 as i32));
    Ok(context.undefined())
}

// Rust translation of original per_thread.js:exit. Property reads/calls stay
// observable: callers may replace emit/reallyExit or the public _exiting flag.
pub(crate) fn exit(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let process = super::process_root(context)?;
    if let Some(code) = args.first() {
        set_exit_property(context, process, "exitCode", *code)?;
    }
    if exec_argv_includes_trace_exit(context, process)? {
        write_exit_trace(context, process)?;
    }
    let key = context.string_rooted("_exiting");
    let exiting = context.get_property_rooted(process, key)?;
    if !context.truthy_rooted(exiting)? {
        let code = public_exit_code(context, process)?;
        emit_exit_event_inner(context, code, ExitEventOrigin::Explicit)?;
    }
    let code = public_exit_code(context, process)?;
    call_process_method(context, process, "reallyExit", &[code])?;
    Ok(context.undefined())
}

/// Whether `process.execArgv` includes `--trace-exit`.
fn exec_argv_includes_trace_exit(
    context: &mut NativeContext<'_>,
    process: RootId,
) -> Result<bool, RootedError> {
    let exec_argv_key = context.string_rooted("execArgv");
    let exec_argv = context.get_property_rooted(process, exec_argv_key)?;
    let trace_flag = context.string_rooted("--trace-exit");
    let includes_key = context.string_rooted("includes");
    let includes = context.get_property_rooted(exec_argv, includes_key)?;
    if !context.is_callable_rooted(includes)? {
        return Ok(false);
    }
    let found = context.call_rooted(includes, exec_argv, &[trace_flag])?;
    context.truthy_rooted(found)
}

fn write_exit_trace(context: &mut NativeContext<'_>, process: RootId) -> Result<(), RootedError> {
    let code = public_exit_code(context, process)?;
    let code = context.to_string(code)?;
    let error = context.error_rooted("Process exiting")?;
    let stack_key = context.string_rooted("stack");
    let stack = context.get_property_rooted(error, stack_key)?;
    let stack = context.to_string(stack)?;
    let mut stderr = std::io::stderr().lock();
    stderr
        .write_all(format!("Process exiting with code {code}\n{stack}\n").as_bytes())
        .map_err(|error| RootedError::host(error.to_string()))
}

fn public_exit_code(
    context: &mut NativeContext<'_>,
    process: RootId,
) -> Result<RootId, RootedError> {
    let key = context.string_rooted("exitCode");
    let code = context.get_property_rooted(process, key)?;
    if context.truthy_rooted(code)? {
        Ok(code)
    } else {
        Ok(context.number(0.0))
    }
}

fn set_exit_property(
    context: &mut NativeContext<'_>,
    process: RootId,
    name: &str,
    value: RootId,
) -> Result<(), RootedError> {
    let key = context.string_rooted(name);
    if context.set_property_rooted(process, key, value, process)? {
        return Ok(());
    }
    let error = context.type_error_rooted(&format!(
        "Cannot assign to read only property '{name}' of object '#<process>'"
    ))?;
    Err(context.throw(error))
}

fn call_process_method(
    context: &mut NativeContext<'_>,
    process: RootId,
    name: &str,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let key = context.string_rooted(name);
    let function = context.get_property_rooted(process, key)?;
    if !context.is_callable_rooted(function)? {
        let error = context.type_error_rooted(&format!("process.{name} is not a function"))?;
        return Err(context.throw(error));
    }
    context.call_rooted(function, process, args)
}

#[derive(Clone, Copy)]
enum ExitEventOrigin {
    Explicit,
    Natural,
}

/// One event algorithm, with distinct explicit and natural emission stages.
/// A replaced reallyExit or a caught listener throw leaves the event loop alive;
/// Node emits again at eventual natural shutdown in those cases.
pub(crate) fn emit_exit_event(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let code = args.first().copied().unwrap_or_else(|| context.number(0.0));
    emit_exit_event_inner(context, code, ExitEventOrigin::Natural)
}

fn emit_exit_event_inner(
    context: &mut NativeContext<'_>,
    code: RootId,
    origin: ExitEventOrigin,
) -> Result<RootId, RootedError> {
    let state = node_state(context);
    let _span = crate::modules::trace_state::EnvironmentSpan::enter(&state, "AtExit");
    if matches!(origin, ExitEventOrigin::Natural)
        && !state.borrow_mut().scheduler.begin_shared_exit()
    {
        return Ok(context.undefined());
    }
    let Some(process) = state.borrow().process.module else {
        return Ok(context.undefined());
    };
    let exiting = context.boolean(true); // AUDIT(TOD-2543 #30) open work order (do it, then delete this comment; never delete it unfixed): derive process._exiting from the shared Exiting state instead of writing it here.
    set_exit_property(context, process, "_exiting", exiting)?;
    let event = context.string_rooted("exit");
    call_process_method(context, process, "emit", &[event, code])?;
    if matches!(origin, ExitEventOrigin::Natural) {
        crate::modules::napi::run_cleanup_hooks(context);
    }
    Ok(context.undefined())
}

pub(crate) fn really_exit(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    // A memory census of the process as it exits (`QUENCH_TRACE=memory`), whose allocation counts
    // after a known amount of work give that work's allocations.
    #[cfg(feature = "profile-memory")]
    context.profile_memory_checkpoint("process_exit");
    let value = args.first().copied().unwrap_or_else(|| context.undefined());
    let mask = context.number(-1.0);
    // Node's native Int32Value boundary exits with zero when coercion throws.
    let code = match context.arithmetic_rooted(NativeArithmetic::BitwiseAnd, value, mask) {
        Ok(value) => context
            .rooted_value(value)
            .and_then(Value::as_number)
            .unwrap_or(0.0) as i32,
        Err(error) => {
            if error.error.is_execution_terminated() {
                return Err(error);
            }
            if let Some(exception) = error.exception {
                context.release_root(exception);
            }
            0
        }
    };
    node_state(context)
        .borrow()
        .process_control
        .request_really_exit(code);
    node_state(context)
        .borrow_mut()
        .scheduler
        .begin_shared_exit();
    context.execution_interrupt_handle().request_termination();
    context.check_execution_interrupt()?;
    Ok(context.undefined())
}

fn invalid_exit_code_type(
    context: &mut NativeContext<'_>,
    value: RootId,
) -> Result<RootId, RootedError> {
    Err(super::super::util_shared_vm::argument_type_error(
        context, value, "code", "number",
    )?)
}

fn exit_code_range_error(
    context: &mut NativeContext<'_>,
    number: f64,
) -> Result<RootId, RootedError> {
    let range = if number.is_finite() && number.fract() == 0.0 {
        format!(">= -{MAX_SAFE_EXIT_CODE:.0} && <= {MAX_SAFE_EXIT_CODE:.0}")
    } else {
        "an integer".to_owned()
    };
    let value = context.number(number);
    Err(super::super::util_shared_vm::out_of_range_error(
        context, "code", &range, value,
    )?)
}

pub(super) fn cleanup_environment(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    state: &Rc<RefCell<crate::host::SharedNodeState>>,
) {
    let _span = crate::modules::trace_state::EnvironmentSpan::enter(state, "RunCleanup");
    crate::modules::net_shared_vm::transport_poll::cleanup(runtime, state);
    super::super::fs_watch_shared_vm::cleanup(runtime);
    super::super::fs_stat_watch_shared_vm::cleanup(runtime);
}

// Exit listeners may submit native work. Accept it, then abandon it without
// executing guest callbacks. Teardown also runs when an exit listener throws.
fn cleanup_native_work(runtime: &mut quench_runtime::Runtime<NodeHost>) {
    let shared = runtime.host_mut().shared_state();
    shared.borrow_mut().native.tasks.shutdown();
    let hooks: Vec<_> = shared.borrow().armed_hooks().collect();
    for hooks in hooks {
        (hooks.teardown)(runtime);
    }
    super::super::cares_binding::cleanup(runtime);
    super::super::performance_binding_shared_vm::cleanup(runtime);
    super::super::pipe_binding::cleanup(runtime);
    super::super::stream_binding::cleanup_requests(runtime);
    super::super::udp_binding::cleanup(runtime);
    super::super::native_async_wrap::cleanup(runtime);
    let callbacks = shared.borrow_mut().scheduler.take_all_shared_immediates();
    for immediate in callbacks {
        let callback = immediate.callback;
        if let Some(execution) = callback.execution {
            // No destroy dispatch is scheduled during final cancellation.
            super::super::async_hooks_shared_vm::clear_context(runtime, &shared, execution.id);
            if let Some(key) = execution.optional_callback {
                runtime.release_root(key);
            }
            runtime.release_root(execution.resource);
        }
        release_callback_roots(runtime, callback.callback, callback.receiver, callback.args);
    }
}

// Builtin native objects remain usable throughout synchronous exit listeners.
pub(super) fn emit_exit(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    code: i32,
) -> Result<(), String> {
    let result = emit_exit_inner(runtime, program, code);
    cleanup_after_exit(runtime);
    result
}

pub(super) fn cleanup_after_exit(runtime: &mut quench_runtime::Runtime<NodeHost>) {
    cleanup_native_work(runtime);
    super::super::zlib_native_shared_vm::cleanup(runtime);
    #[cfg(quench_icu)]
    super::super::icu_binding_shared_vm::cleanup(runtime);
}

fn emit_exit_inner(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    code: i32,
) -> Result<(), String> {
    // Never enter a terminated VM to re-emit an event already run synchronously.
    if runtime
        .host_mut()
        .shared_state()
        .borrow()
        .scheduler
        .shared_is_exiting()
    {
        return Ok(());
    }
    super::super::performance_binding_shared_vm::mark_loop_exit(runtime)?;
    let function = runtime
        .host_function(crate::host::shared_vm::operation!("processEmitExitEvent"))
        .map_err(|error| rooted_error_message(runtime, program, error))?;
    let value = runtime.root(Value::number(code as f64));
    let result = runtime.call_rooted(function, function, &[value]);
    runtime.release_root(function);
    runtime.release_root(value);
    exit_listener_outcome(runtime, program, result)
}

/// Settles the result of the `processEmitExitEvent` call. Node routes exceptions
/// thrown by `exit` listeners through the normal fatal-exception machinery. In
/// particular, an installed `uncaughtException` listener can handle an assertion
/// thrown while the process is already exiting. The default fatal handler sees
/// `_exiting` and therefore does not emit a second exit event.
fn exit_listener_outcome(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    result: Result<RootId, RootedError>,
) -> Result<(), String> {
    match result {
        Ok(result) => {
            runtime.release_root(result);
            Ok(())
        }
        Err(mut error) => {
            let Some(exception) = error.exception else {
                return Err(rooted_error_message(runtime, program, error));
            };
            let routed =
                route_uncaught_exception_value(runtime, program, exception, "uncaughtException");
            let message = match routed {
                Ok(true) => None,
                Ok(false) => Some(format_uncaught_error(runtime, program, &mut error)),
                Err(message) => Some(message),
            };
            runtime.release_root(exception);
            message.map_or(Ok(()), Err)
        }
    }
}
