//! The underlying source of a web readable over a Node readable
//! (`newReadableStreamFromStreamReadable`): `start`, `pull`, `cancel`, and the `data` and
//! `finished` callbacks of the Node stream.
use super::*;

pub(super) fn member(c: &mut Context<'_>, member: Member, args: &[RootId]) -> Outcome {
    match member {
        Member::SourceStart | Member::SinkStart => {
            let [state] = captured(c)?;
            let controller = arg(c, args, 0);
            put(c, state, CONTROLLER, controller)?;
            Ok(c.undefined())
        }
        Member::SourcePull => {
            let [state] = captured(c)?;
            let node = get(c, state, NODE)?;
            call(c, node, "resume", &[])?;
            Ok(c.undefined())
        }
        Member::SourceCancel => {
            let [state] = captured(c)?;
            put_flag(c, state, CANCELED, true)?;
            let node = get(c, state, NODE)?;
            let reason = arg(c, args, 0);
            destroyer(c, node, reason)?;
            Ok(c.undefined())
        }
        Member::SourceData => {
            let [state] = captured(c)?;
            let chunk = arg(c, args, 0);
            source_data(c, state, chunk)
        }
        Member::ReadableToWeb
        | Member::ReadableFromWeb
        | Member::WritableToWeb
        | Member::WritableFromWeb
        | Member::DuplexToWeb
        | Member::DuplexFromWeb
        | Member::SourceFinished
        | Member::SinkWrite
        | Member::SinkAbort
        | Member::SinkClose
        | Member::SinkDrain
        | Member::SinkFinished
        | Member::SinkBackpressureFulfilled
        | Member::SinkBackpressureRejected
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
            source_finished(c, state, error)
        }
    }
}

/// `onData(chunk)`: enqueues the chunk (a Buffer as a Uint8Array) and pauses the Node stream
/// while the queue is full.
fn source_data(c: &mut Context<'_>, state: RootId, chunk: RootId) -> Outcome {
    let mut chunk = chunk;
    let buffer = super::super::intrinsic(c, super::super::key::BUFFER)?;
    let is_buffer = call(c, buffer, "isBuffer", &[chunk])?;
    if c.truthy_rooted(is_buffer)? && !flag(c, state, OBJECT_MODE)? {
        let bytes = c.view_bytes_rooted(chunk).unwrap_or_default();
        chunk = c.uint8_array_from_rooted(bytes)?;
    }
    let controller = get(c, state, CONTROLLER)?;
    call(c, controller, "enqueue", &[chunk])?;
    let desired = get(c, controller, "desiredSize")?;
    if c.to_number(desired)? <= 0.0 {
        let node = get(c, state, NODE)?;
        call(c, node, "pause", &[])?;
    }
    Ok(c.undefined())
}

/// `onFinished(error)`: closes or errors the web readable once the Node stream ends.
fn source_finished(c: &mut Context<'_>, state: RootId, error: RootId) -> Outcome {
    let error = known_internal_error(c, error)?;
    let cleanup = get(c, state, CLEANUP)?;
    let undefined = c.undefined();
    c.call_rooted(cleanup, undefined, &[])?;
    let node = get(c, state, NODE)?;
    let ignore = function(c, Member::Ignore, "", &[])?;
    on(c, node, "error", ignore)?;
    let controller = get(c, state, CONTROLLER)?;
    if c.truthy_rooted(error)? {
        return call(c, controller, "error", &[error]);
    }
    if flag(c, state, CANCELED)? {
        return Ok(c.undefined());
    }
    call(c, controller, "close", &[])
}
