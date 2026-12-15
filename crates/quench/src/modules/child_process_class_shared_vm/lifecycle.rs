//! A child's lifecycle: its signals, its reference to the event loop, its disposal, and the
//! exit, abort and timeout events that end it or arm it.
use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use super::*;

/// The capture slot that holds an abort's kill signal.
const KILL_SIGNAL_CAPTURE: usize = 2;

/// A signal's number, as `convertToValidSignal` accepts it.
fn signal_number(c: &mut Context<'_>, signal: RootId) -> Result<RootId, RootedError> {
    let os = crate::host::shared_vm::commonjs::builtin!(c, "os")?;
    let constants = get(c, os, "constants")?;
    let signals = get(c, constants, "signals")?;
    if let Some(number) = c.rooted_value(signal).and_then(|value| value.as_number()) {
        if number == 0.0 {
            return Ok(signal);
        }
        for key in c.own_keys_rooted(signals)? {
            let value = c.get_property_rooted(signals, key)?;
            if c.rooted_value(value).and_then(|value| value.as_number()) == Some(number) {
                return Ok(signal);
            }
        }
    } else if let Some(name) = c.string_text(signal)? {
        let value = get(c, signals, &name.to_uppercase())?;
        if !is_undefined(c, value) {
            return Ok(value);
        }
    }
    let shown = c.to_string(signal)?;
    Err(super::super::node_errors_shared_vm::throw_coded_type_error(
        c,
        crate::modules::codes::UNKNOWN_SIGNAL,
        &format!("Unknown signal: {shown}"),
    ))
}

pub(crate) fn kill(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let signal = arg(c, args, 0);
    let signal = if is_undefined(c, signal) {
        c.string_rooted(DEFAULT_KILL_SIGNAL)
    } else {
        signal
    };
    let number = signal_number(c, signal)?;
    let handle = get(c, this, "_handle")?;
    if !c.truthy_rooted(handle)? {
        return Ok(c.boolean(false));
    }
    let pid = get(c, this, "pid")?;
    let process = process(c)?;
    match super::super::stream_shared_vm::attempt(call_method(c, process, "kill", &[pid, number]))?
    {
        Ok(result) => {
            let yes = c.boolean(true);
            put(c, this, "killed", yes)?;
            Ok(result)
        }
        Err(_) => Ok(c.boolean(false)),
    }
}

fn reference(c: &mut Context<'_>, this: RootId, referenced: bool) -> Outcome {
    let referenced = c.boolean(referenced);
    invoke(
        c,
        crate::host::shared_vm::operation!("childProcessReference"),
        &[this, referenced],
    )?;
    Ok(c.undefined())
}

pub(crate) fn reference_method(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    reference(c, this, true)
}

pub(crate) fn unreference_method(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    reference(c, this, false)
}

pub(crate) fn dispose_method(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    invoke(
        c,
        crate::host::shared_vm::operation!("childProcessDispose"),
        &[this],
    )?;
    Ok(c.undefined())
}

/// The host reports the child's exit: its timeout and abort subscriptions end, `exit` is
/// emitted with its codes, and the host flushes the child's stdio.
pub(super) fn exited(c: &mut Context<'_>, this: RootId, value: RootId, value2: RootId) -> Done {
    invoke(
        c,
        crate::host::shared_vm::operation!("childProcessPrepareExit"),
        &[this, value, value2],
    )?;
    let timer = get(c, this, TIMEOUT_TIMER)?;
    if !is_nullish(c, timer) {
        let global = c.global_root()?;
        call_method(c, global, "clearTimeout", &[timer])?;
    }
    let signal = get(c, this, ABORT_SIGNAL)?;
    let handler = get(c, this, ABORT_HANDLER)?;
    if !is_nullish(c, signal) && !is_nullish(c, handler) {
        let event = c.string_rooted("abort");
        call_method(c, signal, "removeEventListener", &[event, handler])?;
    }
    let exit_code = get(c, this, "exitCode")?;
    let signal_code = get(c, this, "signalCode")?;
    let event = c.string_rooted("exit");
    call_method(c, this, "emit", &[event, exit_code, signal_code])?;
    let id = get(c, this, CHILD_ID)?;
    invoke(
        c,
        crate::host::shared_vm::operation!("childProcessFlushStdio"),
        &[id],
    )?;
    Ok(())
}

/// The signal an abort or timeout sends: `options.killSignal`, or SIGTERM when unset.
pub(super) fn kill_signal_option(c: &mut Context<'_>, options: RootId) -> Outcome {
    let kill_signal = get(c, options, "killSignal")?;
    if c.truthy_rooted(kill_signal)? {
        Ok(kill_signal)
    } else {
        Ok(c.string_rooted(DEFAULT_KILL_SIGNAL))
    }
}

/// Subscribes the child to `options.signal`: an abort kills it with `kill_signal`, at once
/// when the signal has already aborted.
pub(super) fn subscribe_abort(
    c: &mut Context<'_>,
    this: RootId,
    options: RootId,
    kill_signal: RootId,
) -> Done {
    let signal = get(c, options, "signal")?;
    if !c.truthy_rooted(signal)? {
        return Ok(());
    }
    let abort = closure(
        c,
        crate::host::shared_vm::operation!("childProcessAbort"),
        &[this, signal, kill_signal],
    )?;
    install_members(
        c,
        this,
        &[
            Member::Data(Key::Name(ABORT_SIGNAL), DataValue::Capture(0)),
            Member::Data(Key::Name(ABORT_HANDLER), DataValue::Capture(1)),
        ],
        Attrs::HIDDEN,
        &[signal, abort],
    )?;
    let aborted = get(c, signal, "aborted")?;
    if c.truthy_rooted(aborted)? {
        let undefined = c.undefined();
        c.call_rooted(abort, undefined, &[])?;
    } else {
        let event = c.string_rooted("abort");
        let once = c.object_rooted()?;
        let yes = c.boolean(true);
        put(c, once, "once", yes)?;
        call_method(c, signal, "addEventListener", &[event, abort, once])?;
    }
    Ok(())
}

/// Arms `options.timeout` when it is nonzero and the spawn did not fail: the timer kills the
/// child with `kill_signal`.
pub(super) fn subscribe_timeout(
    c: &mut Context<'_>,
    this: RootId,
    options: RootId,
    kill_signal: RootId,
    failed: bool,
) -> Done {
    let timeout = get(c, options, "timeout")?;
    let timed = c
        .rooted_value(timeout)
        .and_then(|value| value.as_number())
        .is_some_and(|ms| ms != 0.0);
    if timed && !failed {
        let expire = closure(
            c,
            crate::host::shared_vm::operation!("childProcessTimeout"),
            &[this, kill_signal],
        )?;
        let global = c.global_root()?;
        let timer = call_method(c, global, "setTimeout", &[expire, timeout])?;
        install_members(
            c,
            this,
            &[
                Member::Data(Key::Name(TIMEOUT_TIMER), DataValue::Capture(0)),
            ],
            Attrs::HIDDEN,
            &[timer],
        )?;
    }
    Ok(())
}

pub(crate) fn abort(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let child = capture(c, 0)?;
    let signal = capture(c, 1)?;
    let kill_signal = capture(c, KILL_SIGNAL_CAPTURE)?;
    let error = c.error_rooted("The operation was aborted")?;
    let name = c.string_rooted("AbortError");
    put(c, error, "name", name)?;
    let code = c.string_rooted("ABORT_ERR");
    put(c, error, "code", code)?;
    let reason = get(c, signal, "reason")?;
    if !is_undefined(c, reason) {
        put(c, error, "cause", reason)?;
    }
    let report = closure(
        c,
        crate::host::shared_vm::operation!("childProcessReportError"),
        &[child, error],
    )?;
    c.queue_microtask_rooted(report, &[])?;
    call_method(c, child, "kill", &[kill_signal])?;
    Ok(c.undefined())
}

pub(crate) fn report_error(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let child = capture(c, 0)?;
    let error = capture(c, 1)?;
    let event = c.string_rooted("error");
    call_method(c, child, "emit", &[event, error])?;
    Ok(c.undefined())
}

pub(crate) fn timeout(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let child = capture(c, 0)?;
    let kill_signal = capture(c, 1)?;
    let exit_code = get(c, child, "exitCode")?;
    let signal_code = get(c, child, "signalCode")?;
    let running = c
        .rooted_value(exit_code)
        .is_some_and(|value| value.is_null())
        && c.rooted_value(signal_code)
            .is_some_and(|value| value.is_null());
    if running {
        call_method(c, child, "kill", &[kill_signal])?;
    }
    Ok(c.undefined())
}
