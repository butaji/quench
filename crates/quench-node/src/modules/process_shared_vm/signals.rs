//! Signals: `process.kill` and listening for process signals.

use super::*;
use crate::modules::node_errors_shared_vm::ensure_built;
use crate::{modules::js::node_state, modules::node_errors_shared_vm::throw_with_code};

/// Integer `pid` and `signal` after the shared bitwise coercion, as Linux's
/// `process.kill` native reads them.
#[cfg(target_os = "linux")]
fn linux_kill_arguments(
    context: &mut NativeContext<'_>,
    args: &[RootId],
) -> Result<(i32, i32), RootedError> {
    let undefined = context.undefined();
    let zero = context.number(0.0);
    let pid = args.first().copied().unwrap_or(undefined);
    let signal = args.get(1).copied().unwrap_or(undefined);
    let pid = context.bitwise_or_rooted(pid, zero)?;
    let signal = context.bitwise_or_rooted(signal, zero)?;
    let pid = context
        .rooted_value(pid)
        .and_then(|value| value.as_number())
        .expect("bitwise number") as i32;
    let signal = context
        .rooted_value(signal)
        .and_then(|value| value.as_number())
        .expect("bitwise number") as i32;
    Ok((pid, signal))
}

pub(crate) fn kill_native(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    #[cfg(target_os = "linux")]
    let (pid, signal) = linux_kill_arguments(context, args)?;
    #[cfg(not(target_os = "linux"))]
    let (pid, signal) = (
        integer_argument(context, args.first().copied(), "pid")?,
        integer_argument(context, args.get(1).copied(), "signal")?,
    );
    #[cfg(unix)]
    let error = if unsafe { libc::kill(pid, signal) } == 0 {
        0
    } else {
        std::io::Error::last_os_error()
            .raw_os_error()
            .unwrap_or(libc::EINVAL)
    };
    #[cfg(not(unix))]
    let error = libc::ENOSYS;
    #[cfg(target_os = "linux")]
    let error = -error;
    Ok(context.number(error as f64))
}

#[cfg(not(target_os = "linux"))]
fn integer_argument(
    context: &mut NativeContext<'_>,
    value: Option<RootId>,
    name: &str,
) -> Result<i32, RootedError> {
    let Some(value) = value else {
        return Err(RootedError::host(format!("missing process.kill {name}")));
    };
    if let Some(number) = context
        .rooted_value(value)
        .and_then(|value| value.as_number())
    {
        return Ok(number as i32);
    }
    if let Some(text) = context.string_text(value)? {
        if let Ok(number) = text.parse::<i32>() {
            return Ok(number);
        }
    }
    Err(RootedError::host(format!("invalid process.kill {name}")))
}

fn signal_start_error(
    context: &mut NativeContext<'_>,
    error: std::io::Error,
) -> Result<RootedError, RootedError> {
    let Some(errno) = error.raw_os_error() else {
        return Ok(RootedError::host(error.to_string()));
    };
    let code = super::super::util_system_error_shared_vm::system_error_name(-f64::from(errno));
    let error = context.error_rooted(&format!("uv_signal_start {code}"))?;
    let syscall = context.string_rooted("uv_signal_start");
    install(context, error, "syscall", syscall)?;
    let number = context.number(-f64::from(errno));
    install(context, error, "errno", number)?;
    Ok(throw_with_code(context, error, &code))
}

/// Listeners receive the signal's name and number (src/signal_wrap.cc).
fn signal_listener_args(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    name: &str,
) -> Vec<RootId> {
    let event = runtime.string_rooted(name);
    let signal = runtime.string_rooted(name);
    [event, signal]
        .into_iter()
        .chain(signal_number_root(runtime, name))
        .collect()
}

#[cfg(target_os = "linux")]
fn signal_number_root(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    name: &str,
) -> Option<RootId> {
    crate::modules::process_signals_state::signal_number(name)
        .map(|number| runtime.root(quench_runtime::Value::number(f64::from(number))))
}

#[cfg(not(target_os = "linux"))]
fn signal_number_root(_: &mut quench_runtime::Runtime<NodeHost>, _: &str) -> Option<RootId> {
    None
}

pub(super) fn poll_process_signals(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    state: &Rc<RefCell<crate::host::SharedNodeState>>,
) -> Result<bool, String> {
    let pending = state
        .borrow_mut()
        .process
        .signals
        .take_pending()
        .map_err(|error| error.to_string())?;
    if pending.is_empty() {
        return Ok(false);
    }
    let Some(process) = shared_process_root(runtime) else {
        return Ok(false);
    };
    for name in pending {
        let callback = get_rooted_property(runtime, program, process, "emit")?;
        let value = runtime
            .rooted_value(process)
            .ok_or("process root is unavailable")?;
        let receiver = runtime.root(value);
        let args = signal_listener_args(runtime, &name);
        state.borrow_mut().scheduler.queue_shared_next_tick(
            crate::modules::shared_event_loop::SharedCallback {
                execution: None,
                callback,
                receiver,
                args,
            },
        );
    }
    Ok(true)
}

/// Node's public kill overloads and mutable _kill delegation. PID validation
/// follows the shared bitwise/abstract equality operations, including hooks.
pub(crate) fn kill(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let data = context.host_function_data()?;
    let key = context.string_rooted("0");
    let process = context.get_property_rooted(data, key)?;
    // The signal table is built per call: `kill` is rare, and building it at startup cost
    // every run a null-prototype object of every signal name.
    let signals = super::super::os_shared_vm::signal_constants(
        context,
        super::super::process_signals_state::SIGNALS,
    )?;
    let undefined = context.undefined();
    let pid = args.first().copied().unwrap_or(undefined);
    let zero = context.number(0.0);
    let integer = context.bitwise_or_rooted(pid, zero)?;
    ensure_built(context.equal_rooted(pid, integer)?, || {
        super::super::util_shared_vm::argument_type_error(context, pid, "pid", "number")
    })?;
    let signal = args.get(1).copied().unwrap_or(undefined);
    let signal = resolve_kill_signal(context, signals, signal, zero)?;
    let key = context.string_rooted("_kill");
    let operation = context.get_property_rooted(process, key)?;
    let number = match signal {
        KillSignal::Number(number) => number,
        KillSignal::Name(name) => context.get_property_rooted(signals, name)?,
    };
    let returned = context.call_rooted(operation, process, &[pid, number])?;
    if context.truthy_rooted(returned)? {
        return Err(kill_failure(context, returned)?);
    }
    Ok(context.boolean(true))
}

/// The signal argument of `kill` after Node's number-or-name resolution.
enum KillSignal {
    Number(RootId),
    Name(RootId),
}

/// A numeric signal passes through; any other value is a name looked up in
/// `os.constants.signals`, with a missing name defaulting to `SIGTERM`.
fn resolve_kill_signal(
    context: &mut NativeContext<'_>,
    signals: RootId,
    signal: RootId,
    zero: RootId,
) -> Result<KillSignal, RootedError> {
    let integer_signal = context.bitwise_or_rooted(signal, zero)?;
    if context.strict_equal_rooted(signal, integer_signal)? {
        return Ok(KillSignal::Number(signal));
    }
    let signal = if context.truthy_rooted(signal)? {
        signal
    } else {
        context.string_rooted("SIGTERM")
    };
    let number = context.get_property_rooted(signals, signal)?;
    ensure_built(context.truthy_rooted(number)?, || {
        unknown_signal_error(context, signal)
    })?;
    Ok(KillSignal::Name(signal))
}

/// Node's `Unknown signal` TypeError; object names are shown through `util.inspect`.
fn unknown_signal_error(
    context: &mut NativeContext<'_>,
    signal: RootId,
) -> Result<RootedError, RootedError> {
    let undefined = context.undefined();
    let message = if context.is_object_rooted(signal)? {
        // `util` is built on this error path, not for every process start.
        let util = crate::host::shared_vm::commonjs::util_module(context)?;
        let key = context.string_rooted("inspect");
        let inspect = context.get_property_rooted(util, key)?;
        let options = context.null_object_rooted()?;
        let depth = context.number(0.0);
        install(context, options, "depth", depth)?;
        let text = context.call_rooted(inspect, undefined, &[signal, options])?;
        context.to_string(text)?
    } else {
        context.to_string(signal)?
    };
    let error = context.type_error_rooted(&format!("Unknown signal: {message}"))?;
    Ok(throw_with_code(
        context,
        error,
        crate::modules::codes::UNKNOWN_SIGNAL.as_str(),
    ))
}

/// Converts a non-zero return of `process._kill` into Node's `kill` system error.
fn kill_failure(
    context: &mut NativeContext<'_>,
    returned: RootId,
) -> Result<RootedError, RootedError> {
    let errno = context
        .rooted_value(returned)
        .and_then(|value| value.as_number())
        .ok_or_else(|| RootedError::host("process._kill returned a non-numeric error"))?;
    let code = super::super::util_system_error_shared_vm::system_error_name(errno);
    let error = context.error_rooted(&format!("kill {code}"))?;
    let syscall = context.string_rooted("kill");
    install(context, error, "syscall", syscall)?;
    install(context, error, "errno", returned)?;
    Ok(throw_with_code(context, error, &code))
}

pub(crate) fn start_listening_signal(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let value = args.first().copied().unwrap_or_else(|| context.undefined());
    if let Some(name) = context.string_text(value)? {
        let result = node_state(context)
            .borrow_mut()
            .process
            .signals
            .watch(&name);
        if let Err(error) = result {
            return Err(signal_start_error(context, error)?);
        }
    }
    Ok(context.undefined())
}

pub(crate) fn stop_listening_signal(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let event = args.first().copied().unwrap_or_else(|| context.undefined());
    if let Some(name) = context.string_text(event)? {
        let process = node_state(context)
            .borrow()
            .process
            .module
            .ok_or_else(|| RootedError::host("process is not initialized"))?;
        let count = crate::modules::js::get(context, process, "listenerCount")?;
        let count = context.call_rooted(count, process, &[event])?;
        let zero = context.number(0.0);
        if context.strict_equal_rooted(count, zero)? {
            node_state(context)
                .borrow_mut()
                .process
                .signals
                .unwatch(Some(&name));
        }
    }
    Ok(context.undefined())
}
