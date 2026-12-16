//! Abort-signal wiring: `addAbortListener`, `addAbortSignal` and the symbols they use.

use crate::modules::node_errors_shared_vm::{ABORTED, AbortLayout, Cause, abort_error};
use super::*;
use crate::host::shared_vm::operation;
use crate::modules::node_errors_shared_vm::ensure;

pub(crate) fn registered_symbol(c: &mut Context<'_>, key: &str) -> Outcome {
    let global = c.global_root()?;
    let symbol = get(c, global, "Symbol")?;
    let key = c.string_rooted(key);
    call_method(c, symbol, "for", &[key])
}

/// `addAbortListener(signal, listener)` from `events`: the disposable that removes it.
pub(crate) fn add_abort_listener(c: &mut Context<'_>, signal: RootId, listener: RootId) -> Outcome {
    let events = crate::host::shared_vm::commonjs::events_module(c)?;
    let add = get(c, events, "addAbortListener")?;
    let undefined = c.undefined();
    c.call_rooted(add, undefined, &[signal, listener])
}

/// `typeof signal === 'object' && 'aborted' in signal`.
fn is_signal_shaped(c: &mut Context<'_>, signal: RootId) -> Result<bool, RootedError> {
    if !c.is_object_rooted(signal)? || c.is_callable_rooted(signal)? {
        return Ok(false);
    }
    let key = c.string_rooted("aborted");
    c.has_property_rooted(signal, key)
}

/// `addAbortSignal(signal, stream)`, validated.
pub(crate) fn add_abort_signal(c: &mut Context<'_>, signal: RootId, stream: RootId) -> Outcome {
    ensure(!is_signal_shaped(c, signal)?, || crate::modules::util_shared_vm::argument_type_error(
            c,
            signal,
            "signal",
            "AbortSignal",
        )?)?;
    if !is_node_stream(c, stream)? && !is_web_stream(c, stream)? {
        let error = errors::invalid_argument_type(
            c,
            stream,
            "stream",
            "an instance of ReadableStream, WritableStream, or Stream",
        )?;
        return Err(c.throw(error));
    }
    add_abort_signal_unchecked(c, signal, stream)
}

/// `addAbortSignalNoValidate(signal, stream)`: destroy the stream when the signal aborts.
fn add_abort_signal_unchecked(c: &mut Context<'_>, signal: RootId, stream: RootId) -> Outcome {
    if !is_signal_shaped(c, signal)? {
        return Ok(stream);
    }
    let node = is_node_stream(c, stream)?;
    let node = c.boolean(node);
    let on_abort = closure(
        c,
        operation!("streamOnSignalAbort"),
        "",
        &[stream, signal, node],
    )?;
    let aborted = get(c, signal, "aborted")?;
    let undefined = c.undefined();
    if c.truthy_rooted(aborted)? {
        c.call_rooted(on_abort, undefined, &[])?;
    } else {
        let disposable = add_abort_listener(c, signal, on_abort)?;
        let key = intrinsic(c, |i| i.slot(Slot::Dispose))?;
        let dispose = c.get_property_rooted(disposable, key)?;
        eos::eos(c, stream, undefined, dispose)?;
    }
    Ok(stream)
}

pub(crate) fn add_abort_signal_export(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let (signal, stream) = (arg(c, args, 0), arg(c, args, 1));
    add_abort_signal(c, signal, stream)
}

pub(crate) fn add_abort_signal_unchecked_export(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Outcome {
    let (signal, stream) = (arg(c, args, 0), arg(c, args, 1));
    add_abort_signal_unchecked(c, signal, stream)
}

pub(crate) fn on_signal_abort(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let [stream, signal, node] = captures(c)?;
    let error = abort_error(c, ABORTED, AbortLayout::CauseFirst, Some(Cause::Reason(signal)), None)?;
    if c.truthy_rooted(node)? {
        call_method(c, stream, "destroy", &[error])?;
    } else {
        let key = registered_symbol(c, "nodejs.webstream.controllerErrorFunction")?;
        let fail = c.get_property_rooted(stream, key)?;
        c.call_rooted(fail, stream, &[error])?;
    }
    Ok(c.undefined())
}
