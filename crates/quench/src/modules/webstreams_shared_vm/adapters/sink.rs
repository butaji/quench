//! The underlying sink of a web writable over a Node writable
//! (`newWritableStreamFromStreamWritable`): `write` with its backpressure promise, `abort`,
//! `close`, `drain` and the `finished` callback of the Node stream.
use crate::modules::node_errors_shared_vm::{ABORTED, AbortLayout, Cause, abort_error};
use super::steps::react;
use super::*;

pub(super) fn member(c: &mut Context<'_>, member: Member, args: &[RootId]) -> Outcome {
    match member {
        Member::SinkWrite => {
            let [state] = captured(c)?;
            let chunk = arg(c, args, 0);
            sink_write(c, state, chunk)
        }
        Member::SinkBackpressureFulfilled | Member::SinkBackpressureRejected => {
            let [state] = captured(c)?;
            let error = arg(c, args, 0);
            settle_backpressure(c, state, member == Member::SinkBackpressureRejected, error)
        }
        Member::SinkAbort => {
            let [state] = captured(c)?;
            let node = get(c, state, NODE)?;
            let reason = arg(c, args, 0);
            destroyer(c, node, reason)?;
            Ok(c.undefined())
        }
        Member::SinkClose => {
            let [state] = captured(c)?;
            sink_close(c, state)
        }
        Member::SinkDrain => {
            let [state] = captured(c)?;
            sink_drain(c, state)
        }
        Member::ReadableToWeb
        | Member::ReadableFromWeb
        | Member::WritableToWeb
        | Member::WritableFromWeb
        | Member::DuplexToWeb
        | Member::DuplexFromWeb
        | Member::SourceStart
        | Member::SourcePull
        | Member::SourceCancel
        | Member::SourceData
        | Member::SourceFinished
        | Member::SinkStart
        | Member::SinkFinished
        | Member::NodeRead
        | Member::NodeReadResult
        | Member::NodeReadFailed
        | Member::NodeReaderClosed
        | Member::NodeReaderFailed
        | Member::NodeWrite
        | Member::NodeWritev
        | Member::NodeFinal
        | Member::NodeWriteReady
        | Member::NodeWritevReady
        | Member::NodeWriteDone
        | Member::NodeWritevDone
        | Member::NodeWriterClosed
        | Member::NodeWriterFailed
        | Member::NodeDestroy
        | Member::NodeDestroyDone
        | Member::NodeDestroyLater
        | Member::NodeThrowLater
        | Member::Ignore
        | Member::PumpResult
        | Member::PumpSyncValue
        | Member::PumpReady
        | Member::PumpDrained
        | Member::PumpClosed
        | Member::PumpFailed
        | Member::PumpAborted
        | Member::PumpAbortFailed => {
            let [state] = captured(c)?;
            let error = arg(c, args, 0);
            sink_finished(c, state, error)
        }
    }
}

/// The write's backpressure promise settles: cleared, then it rejects with `error` when
/// `rejected`.
fn settle_backpressure(
    c: &mut Context<'_>,
    state: RootId,
    rejected: bool,
    error: RootId,
) -> Outcome {
    let undefined = c.undefined();
    put(c, state, BACKPRESSURE, undefined)?;
    if rejected {
        return Err(c.throw(error));
    }
    Ok(undefined)
}

/// `drain`: releases the write waiting on backpressure, if any.
fn sink_drain(c: &mut Context<'_>, state: RootId) -> Outcome {
    let promise = get(c, state, BACKPRESSURE)?;
    if !is_undefined(c, promise) {
        settle_undefined(c, promise)?;
    }
    Ok(c.undefined())
}

/// `write(chunk)`: the Node stream takes the chunk now, or the write waits on `drain`.
fn sink_write(c: &mut Context<'_>, state: RootId, chunk: RootId) -> Outcome {
    let node = get(c, state, NODE)?;
    let need_drain = get(c, node, "writableNeedDrain")?;
    let accepted = c.truthy_rooted(need_drain)? || {
        let written = call(c, node, "write", &[chunk])?;
        !c.truthy_rooted(written)?
    };
    if accepted {
        let promise = deferred(c)?;
        put(c, state, BACKPRESSURE, promise)?;
        return react(
            c,
            promise,
            Member::SinkBackpressureFulfilled,
            Member::SinkBackpressureRejected,
            &[state],
        );
    }
    Ok(c.undefined())
}

/// `close()`: ends the Node stream once, then resolves with the closing promise.
fn sink_close(c: &mut Context<'_>, state: RootId) -> Outcome {
    let node = get(c, state, NODE)?;
    let closed = get(c, state, CLOSE)?;
    if is_undefined(c, closed) && !truthy_tri(utils::is_writable_ended(c, node)?) {
        let promise = deferred(c)?;
        put(c, state, CLOSE, promise)?;
        call(c, node, "end", &[])?;
        return Ok(promise);
    }
    let undefined = c.undefined();
    put(c, state, CONTROLLER, undefined)?;
    resolved_undefined(c)
}

/// `onFinished(error)`: settles the pending write and close promises, then errors the
/// controller (with the given error, or an abort error for a clean finish with nothing to
/// close).
fn sink_finished(c: &mut Context<'_>, state: RootId, error: RootId) -> Outcome {
    let error = known_internal_error(c, error)?;
    let cleanup = get(c, state, CLEANUP)?;
    let undefined = c.undefined();
    c.call_rooted(cleanup, undefined, &[])?;
    let node = get(c, state, NODE)?;
    let ignore = function(c, Member::Ignore, "", &[])?;
    on(c, node, "error", ignore)?;
    let backpressure = get(c, state, BACKPRESSURE)?;
    let closed = get(c, state, CLOSE)?;
    let controller = get(c, state, CONTROLLER)?;
    if !is_nullish(c, error) {
        if !is_undefined(c, backpressure) {
            fail(c, backpressure, error)?;
        }
        if !is_undefined(c, closed) {
            fail(c, closed, error)?;
            put(c, state, CLOSE, undefined)?;
        }
        call(c, controller, "error", &[error])?;
        put(c, state, CONTROLLER, undefined)?;
        return Ok(undefined);
    }
    if !is_undefined(c, closed) {
        settle_undefined(c, closed)?;
        put(c, state, CLOSE, undefined)?;
        return Ok(undefined);
    }
    let abort = abort_error(c, ABORTED, AbortLayout::CodeName, None, None)?;
    call(c, controller, "error", &[abort])?;
    put(c, state, CONTROLLER, undefined)?;
    Ok(undefined)
}
