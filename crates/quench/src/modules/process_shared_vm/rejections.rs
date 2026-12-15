//! Promise rejections: `unhandledRejection` and `rejectionHandled` dispatch and the error an unhandled one becomes.

use super::super::async_hook_registry_shared_vm::HookKind;
use super::*;

pub(super) fn dispatch_promise_rejection_batch(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    events: Vec<PromiseRejectionEvent>,
) -> Result<(), String> {
    let mut events = events.into_iter();
    while let Some(event) = events.next() {
        let result = dispatch_promise_rejection(runtime, program, event);
        release_promise_rejection_event(runtime, event);
        if let Err(error) = result {
            for event in events {
                release_promise_rejection_event(runtime, event);
            }
            return Err(error);
        }
    }
    Ok(())
}

fn release_promise_rejection_event(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    event: PromiseRejectionEvent,
) {
    match event {
        PromiseRejectionEvent::Unhandled {
            promise, reason, ..
        } => {
            runtime.release_root(promise);
            runtime.release_root(reason);
        }
        PromiseRejectionEvent::Handled { promise, .. } => {
            runtime.release_root(promise);
        }
    }
}

fn dispatch_promise_rejection(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    event: PromiseRejectionEvent,
) -> Result<(), String> {
    if let PromiseRejectionEvent::Unhandled { promise, .. } = event {
        runtime
            .mark_promise_rejection_reported(promise)
            .map_err(|error| rooted_error_message(runtime, program, error))?;
    }
    match event {
        PromiseRejectionEvent::Unhandled {
            id,
            promise,
            reason,
        } => dispatch_unhandled_rejection(runtime, program, id, promise, reason),
        PromiseRejectionEvent::Handled { id, promise } => {
            let handled = emit_process_event(runtime, program, "rejectionHandled", &[promise])?;
            if !handled {
                let message =
                    format!("Promise rejection was handled asynchronously (rejection id: {id})");
                schedule_rejection_warning(
                    runtime,
                    program,
                    "PromiseRejectionHandledWarning",
                    &message,
                    WarningPayload::Error {
                        stack: None,
                        id: Some(id),
                    },
                )?;
            }
            Ok(())
        }
    }
}

fn dispatch_unhandled_rejection(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    id: u64,
    promise: RootId,
    reason: RootId,
) -> Result<(), String> {
    let mode = runtime
        .host_mut()
        .shared_state()
        .borrow()
        .unhandled_rejection_mode;
    match mode {
        UnhandledRejectionMode::None => {
            emit_process_event(runtime, program, "unhandledRejection", &[reason, promise])?;
        }
        UnhandledRejectionMode::Warn => {
            emit_process_event(runtime, program, "unhandledRejection", &[reason, promise])?;
            schedule_unhandled_rejection_warnings(runtime, program, id, reason)?;
        }
        UnhandledRejectionMode::Throw => {
            let handled =
                emit_process_event(runtime, program, "unhandledRejection", &[reason, promise])?;
            if !handled {
                route_unhandled_rejection(runtime, program, promise, reason)?;
            }
        }
        UnhandledRejectionMode::Strict => {
            route_unhandled_rejection(runtime, program, promise, reason)?;
            let handled =
                emit_process_event(runtime, program, "unhandledRejection", &[reason, promise])?;
            if !handled {
                schedule_unhandled_rejection_warnings(runtime, program, id, reason)?;
            }
        }
    }
    Ok(())
}

fn route_unhandled_rejection(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    promise: RootId,
    reason: RootId,
) -> Result<(), String> {
    let async_id = super::super::async_hooks_shared_vm::promise_async_id(runtime, promise)
        .map_err(|error| rooted_error_message(runtime, program, error))?;
    let (exception, owned_exception) = unhandled_rejection_exception(runtime, program, reason)?;
    let shared = runtime.host_mut().shared_state();
    let scope = async_id.map(|id| {
        super::super::async_hooks_shared_vm::enter_resource_context(&shared, id, promise)
    });
    let before = match async_id {
        Some(id) => emit_rejection_hook(runtime, program, HookKind::Before, id),
        None => Ok(()),
    };
    let routed = before.and_then(|()| {
        route_uncaught_exception_value(runtime, program, exception, "unhandledRejection")
    });
    let result = match routed {
        Ok(true) => Ok(()),
        Ok(false) => terminate_unhandled_rejection(runtime, program, exception),
        Err(handler_error) => Err(handler_error),
    };
    let result = match (result, async_id) {
        (Ok(()), Some(id)) => emit_rejection_hook(runtime, program, HookKind::After, id),
        (result, _) => result,
    };
    drop(scope);
    if let Some(exception) = owned_exception {
        runtime.release_root(exception);
    }
    result
}

/// Emits one async hook of a rejected promise's resource, its failure as a rooted message.
fn emit_rejection_hook(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    kind: HookKind,
    id: u64,
) -> Result<(), String> {
    super::super::async_hook_registry_shared_vm::emit_runtime(runtime, kind, id)
        .map_err(|error| rooted_error_message(runtime, program, error))
}

fn terminate_unhandled_rejection(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    exception: RootId,
) -> Result<(), String> {
    // The caller owns the exception until fatal formatting has finished.
    let mut failure = RootedError::host("unhandled Promise rejection");
    failure.exception = Some(exception);
    Err(format_uncaught_error(runtime, program, &mut failure))
}

fn unhandled_rejection_exception(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    reason: RootId,
) -> Result<(RootId, Option<RootId>), String> {
    let is_error = runtime
        .is_error_rooted(reason)
        .map_err(|error| rooted_error_message(runtime, program, error))?;
    if is_error
        || runtime
            .has_own_property_rooted(reason, "stack")
            .map_err(|error| rooted_error_message(runtime, program, error))?
    {
        return Ok((reason, None));
    }

    let rejected = detail_string_rooted(runtime, program, reason)?;
    let message = format!(
        "This error originated either by throwing inside of an async function without a catch block, or by rejecting a promise which was not handled with .catch(). The promise rejected with the reason \"{rejected}\"."
    );
    let exception = unhandled_exception_root(runtime, program, &message)?;
    Ok((exception, Some(exception)))
}

fn unhandled_exception_root(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    message: &str,
) -> Result<RootId, String> {
    let mut temporary_roots = Vec::new();
    let result = (|| {
        let exception = runtime
            .error_rooted(message)
            .map_err(|error| rooted_error_message(runtime, program, error))?;
        temporary_roots.push(exception);
        set_rooted_text_property(
            runtime,
            program,
            exception,
            "code",
            crate::modules::codes::UNHANDLED_REJECTION.as_str(),
        )?;
        set_rooted_text_property(
            runtime,
            program,
            exception,
            "name",
            "UnhandledPromiseRejection",
        )?;
        let value = runtime
            .rooted_value(exception)
            .ok_or_else(|| "unhandled rejection Error root expired".to_owned())?;
        Ok(runtime.root(value))
    })();
    for root in temporary_roots {
        runtime.release_root(root);
    }
    result
}

pub(super) fn detail_string_rooted(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    value: RootId,
) -> Result<String, String> {
    runtime
        .detail_string_rooted(value)
        .map_err(|error| rooted_error_message(runtime, program, error))
}

pub(super) fn own_stack_string(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    reason: RootId,
) -> Result<Option<String>, String> {
    let is_error = runtime
        .is_error_rooted(reason)
        .map_err(|error| rooted_error_message(runtime, program, error))?;
    let has_stack = is_error
        || runtime
            .has_own_property_rooted(reason, "stack")
            .map_err(|error| rooted_error_message(runtime, program, error))?;
    if !has_stack {
        return Ok(None);
    }
    let stack = get_rooted_property(runtime, program, reason, "stack")?;
    let text = runtime
        .string_text_rooted(stack)
        .map_err(|error| rooted_error_message(runtime, program, error));
    runtime.release_root(stack);
    text
}

pub(super) fn get_rooted_property(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    object: RootId,
    name: &str,
) -> Result<RootId, String> {
    let key = runtime.string_rooted(name);
    let property = runtime.get_property_rooted(object, key);
    runtime.release_root(key);
    property.map_err(|error| rooted_error_message(runtime, program, error))
}

pub(super) fn set_rooted_text_property(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    object: RootId,
    name: &str,
    text: &str,
) -> Result<(), String> {
    let key = runtime.string_rooted(name);
    let value = runtime.string_rooted(text);
    let result = runtime.set_property_rooted(object, key, value, object);
    runtime.release_root(key);
    runtime.release_root(value);
    match result {
        Ok(true) => Ok(()),
        Ok(false) => Err(format!("cannot set rejection Error.{name}")),
        Err(error) => Err(rooted_error_message(runtime, program, error)),
    }
}

pub(super) fn rooted_error_message(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    error: RootedError,
) -> String {
    let message = runtime.format_error(program, &error.error);
    if let Some(exception) = error.exception {
        runtime.release_root(exception);
    }
    message
}
