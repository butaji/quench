//! Dynamic C++ fatal-exception boundary, separated from the replaceable default.
use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use crate::modules::js::{Context, get, node_state};
use crate::modules::process_state::ProcessControl;
use quench_runtime::{RootId, RootedError, Value};
fn process(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    node_state(c)
        .borrow()
        .process
        .module
        .ok_or_else(|| RootedError::host("process is not initialized"))
}
fn set(c: &mut Context<'_>, object: RootId, name: &str, value: RootId) -> Result<(), RootedError> {
    let key = c.string_rooted(name);
    if c.set_property_rooted(object, key, value, object)? {
        return Ok(());
    }
    let error = c.type_error_rooted(&format!(
        "Cannot assign to read only property '{name}' of object '#<process>'"
    ))?;
    Err(c.throw(error))
}
fn discard(c: &mut Context<'_>, error: RootedError) -> Result<(), RootedError> {
    if error.error.is_execution_terminated() {
        return Err(error);
    }
    if let Some(exception) = error.exception {
        c.release_root(exception);
    }
    Ok(())
}
pub(crate) fn install(c: &mut Context<'_>, process: RootId) -> Result<(), RootedError> {
    let name = if node_state(c).borrow().modules.messaging.is_worker() {
        "workerOnGlobalUncaughtException"
    } else {
        ""
    };
    let function = c.host_function_named(
        crate::host::shared_vm::operation!("processDefaultFatalException"),
        name,
    )?;
    let key = c.string_rooted("_fatalException");
    install_members(
        c,
        process,
        &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[function],
    )?;
    Ok(())
}
/// Every invocation observes the current public getter and callable. Exact false
/// is the sole unhandled return; JavaScript falsy values remain handled.
pub(crate) fn dispatch(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let process = process(c)?;
    let exception = args.first().copied().unwrap_or_else(|| c.undefined());
    let from_promise = args.get(1).copied().unwrap_or_else(|| c.boolean(false));
    let hook = match get(c, process, "_fatalException") {
        Ok(hook) => hook,
        Err(error) => {
            discard(c, error)?;
            return Ok(c.boolean(true));
        }
    };
    let control = node_state(c).borrow().process_control.clone();
    if !c.is_callable_rooted(hook)? {
        control.request_fatal_uncaught(
            super::node_protocol_constants::ExitCode::InvalidFatalExceptionMonkeyPatching as i32,
        );
        return Ok(c.boolean(false));
    }
    let value = call_hook(c, hook, process, exception, from_promise, &control)?;
    let handled = c.rooted_value(value).and_then(Value::as_bool) != Some(false);
    if !handled && control.requested_exit_code().is_none() {
        let code = control
            .exit_code()
            .unwrap_or(super::node_protocol_constants::ExitCode::GenericUserError as i32);
        control.request_fatal_uncaught(code);
    }
    Ok(c.boolean(handled))
}
/// Calls the fatal-exception hook; a throw that is not termination also marks the handler failed.
fn call_hook(
    c: &mut Context<'_>,
    hook: RootId,
    process: RootId,
    exception: RootId,
    from_promise: RootId,
    control: &ProcessControl,
) -> Result<RootId, RootedError> {
    match c.call_rooted(hook, process, &[exception, from_promise]) {
        Ok(value) => Ok(value),
        Err(error) => {
            if !error.error.is_execution_terminated() && control.requested_exit_code().is_none() {
                control.fail_fatal_exception_handler();
            }
            Err(error)
        }
    }
}

/// Node's default `process._fatalException`: route to the exception listeners, else mark
/// the process exiting and emit 'exit'. A worker's fatal exception then reaches its parent
/// through the uncaught-error report (`worker_shared_vm::capture_fatal`).
pub(crate) fn default_handler(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let exception = args.first().copied().unwrap_or_else(|| c.undefined());
    let from_promise = args.get(1).copied().unwrap_or_else(|| c.boolean(false));
    let origin = if c.truthy_rooted(from_promise)? {
        "unhandledRejection"
    } else {
        "uncaughtException"
    };
    if super::process_exception_route::route(c, exception, origin)? {
        return Ok(c.boolean(true));
    }
    // The original default emits exit itself; a user replacement returning
    // false bypasses this block and therefore emits no exit event.
    let process = process(c)?;
    let result = (|| {
        let exiting = get(c, process, "_exiting")?;
        if !c.truthy_rooted(exiting)? {
            let yes = c.boolean(true);
            set(c, process, "_exiting", yes)?;
            let code =
                c.number(super::node_protocol_constants::ExitCode::GenericUserError as i32 as f64);
            set(c, process, "exitCode", code)?;
            let emit = get(c, process, "emit")?;
            let event = c.string_rooted("exit");
            c.call_rooted(emit, process, &[event, code])?;
        }
        Ok(())
    })();
    if let Err(error) = result {
        discard(c, error)?;
    }
    Ok(c.boolean(false))
}
