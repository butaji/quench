//! Uncaught exceptions: the capture callback, routing an uncaught value or callback failure, and the fatal report.

use super::*;
use crate::host::shared_vm::operation;
use crate::modules::js::node_state;
use crate::modules::node_errors_shared_vm::ensure_built;
use crate::modules::shared_event_loop::ExitEventOrigin;

fn capture_state(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    node_state(context)
        .borrow()
        .process
        .capture_state
        .ok_or_else(|| RootedError::host("process capture state is not initialized"))
}

pub(crate) fn set_uncaught_exception_capture_callback(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let Some(callback) = args.first().copied() else {
        return Err(uncaught_capture_type_error(context, None)?);
    };
    let is_null = context.rooted_value(callback).is_some_and(Value::is_null);
    ensure_built(!(!is_null && !context.is_callable_rooted(callback)?), || {
        uncaught_capture_type_error(context, Some(callback))})?;
    let state = capture_state(context)?;
    if !is_null {
        reject_active_capture(context, state)?;
    }
    context.assign_named_property_rooted(state, quench_runtime::static_name!("captureFn"), callback)?;
    sync_report_flag(context, state, is_null)?;
    Ok(context.undefined())
}

/// A capture callback cannot replace an active one.
fn reject_active_capture(
    context: &mut NativeContext<'_>,
    state: RootId,
) -> Result<(), RootedError> {
    let current_key = context.string_rooted("captureFn");
    let current = context.get_property_rooted(state, current_key)?;
    if context
        .rooted_value(current)
        .is_some_and(|value| !value.is_null())
    {
        let error = context.error_rooted(
            "`process.setupUncaughtExceptionCapture()` was called while a capture callback was already active",
        )?;
        super::super::node_errors_shared_vm::decorate_error(
            context,
            error,
            crate::modules::codes::UNCAUGHT_EXCEPTION_CAPTURE_ALREADY_SET,
        )?;
        return Err(context.throw(error));
    }
    Ok(())
}

/// `process.report.reportOnUncaughtException` is the native setting this toggles: an installed
/// capture callback turns it off, and the last release restores the saved flag.
fn sync_report_flag(
    context: &mut NativeContext<'_>,
    state: RootId,
    is_null: bool,
) -> Result<(), RootedError> {
    use super::super::report_configuration_shared_vm::{
        report_on_uncaught_exception, set_report_on_uncaught_exception,
    };
    use crate::modules::js::get;
    if is_null {
        let auxiliary = get(context, state, "auxiliaryCallbacks")?;
        let length = get(context, auxiliary, "length")?;
        let zero = context.number(0.0);
        if context.strict_equal_rooted(length, zero)? {
            let flag = get(context, state, "reportFlag")?;
            let flag = context.truthy_rooted(flag)?;
            set_report_on_uncaught_exception(context, flag);
        }
    } else {
        let enabled = report_on_uncaught_exception(context);
        let enabled = context.boolean(enabled);
        context.assign_named_property_rooted(state, quench_runtime::static_name!("reportFlag"), enabled)?;
        set_report_on_uncaught_exception(context, false);
    }
    Ok(())
}

pub(crate) fn has_uncaught_exception_capture_callback(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let state = capture_state(context)?;
    let key = context.string_rooted("captureFn");
    let callback = context.get_property_rooted(state, key)?;
    let has_callback = context
        .rooted_value(callback)
        .is_some_and(|value| !value.is_null());
    Ok(context.boolean(has_callback))
}

pub(crate) fn add_uncaught_exception_capture_callback(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let Some(callback) = args.first().copied() else {
        return Err(uncaught_capture_type_error(context, None)?);
    };
    ensure_built(context.is_callable_rooted(callback)?, || {
        uncaught_capture_type_error(context, Some(callback))})?;

    let state = capture_state(context)?;
    let auxiliary = crate::modules::js::get(context, state, "auxiliaryCallbacks")?;
    let length = crate::modules::js::get(context, auxiliary, "length")?;
    let zero = context.number(0.0);
    let capture_fn = crate::modules::js::get(context, state, "captureFn")?;
    let no_primary = context.rooted_value(capture_fn).is_some_and(Value::is_null);
    let no_auxiliary = context.strict_equal_rooted(length, zero)?;
    let process = node_state(context)
        .borrow()
        .process
        .module
        .ok_or_else(|| RootedError::host("process is not initialized"))?;
    if no_primary && no_auxiliary {
        let report = crate::modules::js::get(context, process, "report")?;
        let flag = crate::modules::js::get(context, report, "reportOnUncaughtException")?;
        context.assign_named_property_rooted(state, quench_runtime::static_name!("reportFlag"), flag)?;
        let no = context.boolean(false);
        context.assign_named_property_rooted(report, quench_runtime::static_name!("reportOnUncaughtException"), no)?;
    }

    let push_key = context.string_rooted("push");
    let push = context.get_property_rooted(auxiliary, push_key)?;
    context.call_rooted(push, auxiliary, &[callback])?;
    Ok(context.undefined())
}

fn uncaught_capture_type_error(
    context: &mut NativeContext<'_>,
    value: Option<RootId>,
) -> Result<RootedError, RootedError> {
    let value = value.unwrap_or_else(|| context.undefined());
    super::super::util_shared_vm::argument_type_error(context, value, "fn", "function or null")
}

// Match execution.js fatal policy: an exception while already exiting does
// not overwrite the chosen code or emit another fatal exit event.
pub(crate) fn finish_after_uncaught_error(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    error: &quench_runtime::JsError,
) -> Result<bool, String> {
    let control = runtime
        .host_mut()
        .shared_state()
        .borrow()
        .process_control
        .clone();
    let routed = emit_uncaught_exception(runtime, program, error);
    if control.requested_exit_code().is_some() {
        let exit = finish_requested_exit(runtime, program);
        if control.fatal_uncaught_requested() {
            return routed.and_then(|_| exit.map(|_| false));
        }
        if control.fatal_exception_handler_failed() {
            return routed.and(exit).map(|_| true);
        }
        if let Err(error) = exit {
            control.fail_fatal_exception_handler();
            return Err(error);
        }
        return Ok(true);
    }
    if matches!(&routed, Ok(true)) {
        finish_execution(runtime, program)?;
        return Ok(true);
    }
    let handler_error = routed.err();
    let state = runtime.host_mut().shared_state();
    cleanup_environment(runtime, &state);
    state
        .borrow_mut()
        .scheduler
        .begin_shared_exit(ExitEventOrigin::Fatal);
    cleanup_after_exit(runtime);
    handler_error.map_or(Ok(false), Err)
}

fn emit_uncaught_exception(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    error: &quench_runtime::JsError,
) -> Result<bool, String> {
    let Some(value) = error.thrown_value() else {
        return Ok(false);
    };
    let exception = runtime.root(value);
    let handled = route_uncaught_exception_value(runtime, program, exception, "uncaughtException");
    runtime.release_root(exception);
    handled
}

pub(crate) fn route_uncaught_exception_value(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    exception: RootId,
    origin: &str,
) -> Result<bool, String> {
    let operation = runtime
        .host_function(operation!("processDispatchFatalException",))
        .map_err(|error| rooted_error_message(runtime, program, error))?;
    let receiver = runtime.root(Value::UNDEFINED);
    let from_promise = runtime.root(if origin == "unhandledRejection" {
        Value::TRUE
    } else {
        Value::FALSE
    });
    let result = runtime.call_rooted(operation, receiver, &[exception, from_promise]);
    runtime.release_root(operation);
    runtime.release_root(receiver);
    runtime.release_root(from_promise);
    let result = result.map_err(|error| rooted_error_message(runtime, program, error))?;
    let handled = runtime.rooted_value(result).and_then(Value::as_bool) == Some(true);
    runtime.release_root(result);
    if !handled && origin == "uncaughtException" {
        let shared_state = runtime.host_mut().shared_state();
        let abort_on_uncaught = shared_state.borrow().exec_argv.iter().any(|argument| {
            matches!(
                argument.as_str(),
                "--abort-on-uncaught-exception" | "--abort_on_uncaught_exception"
            )
        });
        if abort_on_uncaught {
            std::process::abort();
        }
    }
    Ok(handled)
}

pub(in crate::modules) fn route_callback_failure(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    mut failure: RootedError,
) -> Result<(), String> {
    if runtime
        .host_mut()
        .shared_state()
        .borrow()
        .process_control
        .requested_exit_code()
        .is_some()
    {
        if let Some(exception) = failure.exception {
            runtime.release_root(exception);
        }
        return Err("process.exit".to_owned());
    }
    let Some(exception) = failure.exception else {
        return Err(runtime.format_rooted_error(program, &mut failure));
    };
    route_uncaught_failure(runtime, program, exception, &mut failure)
}

/// Routes a thrown `exception` (rooted in `failure`) to `uncaughtException` listeners and
/// releases its root: handled, or the uncaught error's text when nobody listens.
pub(super) fn route_uncaught_failure(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    exception: RootId,
    failure: &mut RootedError,
) -> Result<(), String> {
    let routed = route_uncaught_exception_value(runtime, program, exception, "uncaughtException");
    let result = match routed {
        Ok(true) => Ok(()),
        Ok(false) => Err(format_uncaught_error(runtime, program, failure)),
        Err(handler_error) => Err(handler_error),
    };
    runtime.release_root(exception);
    result
}

/// The text Node prints for an uncaught `error`: its own fatal-exception enhancer
/// (`internal/errors`' `fatalExceptionStackEnhancers.afterInspector`), which inspects the
/// error with its own properties (an `ERR_DLOPEN_FAILED` error's `code`) and falls back to
/// its `stack`. `None` when the enhancer cannot be reached or gives no string.
fn fatal_error_text(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    error: RootId,
) -> Option<String> {
    let mut roots = Vec::new();
    let text = (|| {
        let global = runtime.global_root().ok()?;
        roots.push(global);
        let require = runtime
            .get_named_property_rooted(global, crate::host::shared_vm::commonjs::BOOTSTRAP_REQUIRE)
            .ok()?;
        roots.push(require);
        let specifier = runtime.string_rooted("internal/errors");
        roots.push(specifier);
        let errors = runtime.call_rooted(require, global, &[specifier]).ok()?;
        roots.push(errors);
        let enhancers = runtime
            .get_named_property_rooted(errors, quench_runtime::static_name!("fatalExceptionStackEnhancers"))
            .ok()?;
        roots.push(enhancers);
        let after = runtime
            .get_named_property_rooted(enhancers, quench_runtime::static_name!("afterInspector"))
            .ok()?;
        roots.push(after);
        let text = runtime.call_rooted(after, enhancers, &[error]).ok()?;
        roots.push(text);
        runtime.string_text_rooted(text).ok().flatten()
    })();
    for root in roots {
        runtime.release_root(root);
    }
    text
}

/// Build fatal output only after exception handlers decline it. Source text is
/// the compiler snapshot; a guest can rewrite or remove its file after loading.
fn exception_stack(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    exception: RootId,
) -> Option<String> {
    if !runtime.is_error_rooted(exception).ok()? {
        return None;
    }
    if let Some(text) = fatal_error_text(runtime, exception) {
        return Some(text);
    }
    let key = runtime.string_rooted("stack");
    let value = runtime.get_property_rooted(exception, key);
    runtime.release_root(key);
    match value {
        Ok(value) => {
            let text = runtime.string_text_rooted(value).ok().flatten();
            runtime.release_root(value);
            text
        }
        Err(error) => {
            if let Some(exception) = error.exception {
                runtime.release_root(exception);
            }
            None
        }
    }
}

/// The source line's tabs are kept and every other character becomes spaces up to the column.
fn caret_line(source: &str, column: usize) -> String {
    let mut output = String::new();
    let mut remaining = column;
    for character in source.chars() {
        if remaining == 0 {
            break;
        }
        if character == '\t' {
            output.push('\t');
        } else {
            output.extend(std::iter::repeat_n(
                ' ',
                character.len_utf16().min(remaining),
            ));
        }
        remaining = remaining.saturating_sub(character.len_utf16());
    }
    output.push_str("^\n");
    output
}

pub(crate) fn format_uncaught_error(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    error: &mut RootedError,
) -> String {
    // A worker hands its fatal exception to the parent's 'error' event.
    crate::modules::worker_shared_vm::capture_fatal(runtime, error.exception);
    let stack = error
        .exception
        .and_then(|exception| exception_stack(runtime, exception));
    let body = stack.unwrap_or_else(|| runtime.format_rooted_error(program, error));
    let mut output = String::new();
    if let Some((file, line, column, source)) = error.error.source_location() {
        output.push_str(&format!("{file}:{line}\n"));
        if let Some(source) = source {
            output.push_str(source);
            output.push('\n');
            output.push_str(&caret_line(source, column.saturating_sub(1) as usize));
        }
        output.push('\n');
    }
    output.push_str(&body);
    output.push_str(&format!("\n\nNode.js v{}", process_state::NODE_VERSION));
    output
}
