//! The reader and writer steps the Node callbacks drive, the promise reactions that chain
//! them, and the teardown of a Node stream over a reader and/or writer.
use super::*;

/// A string chunk as the writable side converts it (`encoder.encode` or `Buffer.from`).
pub(super) fn convert_chunk(
    c: &mut Context<'_>,
    state: RootId,
    chunk: RootId,
    encoding: RootId,
) -> Outcome {
    let is_string = matches!(
        c.value_type_rooted(chunk),
        Some(quench_runtime::ValueType::String)
    );
    if !is_string || !flag(c, state, DECODE_STRINGS)? || flag(c, state, OBJECT_MODE)? {
        return Ok(chunk);
    }
    let encoding_text = if is_undefined(c, encoding) {
        "utf8".to_owned()
    } else {
        c.to_string(encoding)?.to_ascii_lowercase()
    };
    if matches!(encoding_text.as_str(), "utf8" | "utf-8") {
        let units = c.string_code_units(chunk)?.unwrap_or_default();
        return c.uint8_array_from_rooted(String::from_utf16_lossy(&units).into_bytes());
    }
    let buffer = super::super::intrinsic(c, super::super::key::BUFFER)?;
    let bytes = call(c, buffer, "from", &[chunk, encoding])?;
    let parts = super::super::view_parts(c, bytes)?
        .ok_or_else(|| RootedError::host("Buffer.from made no view"))?;
    super::super::uint8_view(c, parts.buffer, parts.offset, parts.length)
}

/// The writer's `write(chunk)` as a promise.
pub(super) fn writer_write(c: &mut Context<'_>, state: RootId, chunk: RootId) -> Outcome {
    let writer = get(c, state, WRITER)?;
    let stream = get(c, writer, readable::field::STREAM)?;
    if is_undefined(c, stream) {
        return super::super::rejected_with(
            c,
            WebError::InvalidState("Writer is not bound to a WritableStream"),
        );
    }
    writable::writer_write(c, writer, chunk)
}

pub(super) fn writer_ready(c: &mut Context<'_>, state: RootId) -> Outcome {
    let writer = get(c, state, WRITER)?;
    get(c, writer, READY)
}

/// The reader's `read()` as a promise of the next result.
pub(super) fn reader_read(c: &mut Context<'_>, state: RootId) -> Outcome {
    let reader = get(c, state, READER)?;
    let stream = get(c, reader, readable::field::STREAM)?;
    if is_undefined(c, stream) {
        return super::super::rejected_with(
            c,
            WebError::InvalidState("The reader is not attached to a stream"),
        );
    }
    let promise = deferred(c)?;
    let request = new_request(
        c,
        ReadSteps::Default,
        &[PROMISE, crate::modules::keys::KIND],
        &[promise],
    )?;
    readable::default_reader_read(c, reader, request)?;
    Ok(promise)
}

/// The writer's `close()` as a promise, rejected when a close is already in flight.
pub(super) fn writer_close(c: &mut Context<'_>, state: RootId) -> Outcome {
    let writer = get(c, state, WRITER)?;
    let stream = get(c, writer, readable::field::STREAM)?;
    if is_undefined(c, stream) {
        return super::super::rejected_with(
            c,
            WebError::InvalidState("Writer is not bound to a WritableStream"),
        );
    }
    if writable::close_queued_or_in_flight(c, stream)? {
        return super::super::rejected_with(
            c,
            WebError::InvalidState("Failure to close WritableStream"),
        );
    }
    writable::writer_close(c, writer)
}

/// `promise.then(fulfilled, rejected)` with both reactions made over `captures`.
pub(super) fn react(
    c: &mut Context<'_>,
    promise: RootId,
    fulfilled: Member,
    rejected: Member,
    captures: &[RootId],
) -> Outcome {
    let fulfilled = function(c, fulfilled, "", captures)?;
    let rejected = function(c, rejected, "", captures)?;
    then(c, promise, fulfilled, rejected)
}

/// Calls a Node stream callback; a throw destroys the stream on the next tick (or rethrows
/// there, for `destroy`'s callback).
pub(super) fn invoke_callback(
    c: &mut Context<'_>,
    state: RootId,
    callback: RootId,
    error: RootId,
    rethrow: bool,
) -> Done {
    let undefined = c.undefined();
    if let Err(thrown) = super::super::attempt(c.call_rooted(callback, undefined, &[error]))? {
        let task = function(
            c,
            if rethrow {
                Member::NodeThrowLater
            } else {
                Member::NodeDestroyLater
            },
            "",
            &[state, thrown],
        )?;
        crate::modules::shared_event_loop::queue_next_tick(c, task, undefined, &[])?;
    }
    Ok(())
}

/// The writable side of a destroyed Node stream: `closeWriter()` of a duplex, else
/// `writer.close()` for a clean end or `writer.abort(error)`.
fn end_writable_side(c: &mut Context<'_>, state: RootId, error: RootId, duplex: bool) -> Outcome {
    if !duplex && is_nullish(c, error) {
        return writer_close(c, state);
    }
    let writer = get(c, state, WRITER)?;
    let stream = get(c, writer, readable::field::STREAM)?;
    // A duplex's `closeWriter()`: `await writer.abort(error)`.
    writable::abort(c, stream, error)
}

/// The readable side of a destroyed Node stream: `reader.cancel(error)`.
fn end_readable_side(c: &mut Context<'_>, state: RootId, error: RootId) -> Outcome {
    let reader = get(c, state, READER)?;
    let stream = get(c, reader, readable::field::STREAM)?;
    if is_undefined(c, stream) {
        return super::super::rejected_with(
            c,
            WebError::InvalidState("The reader is not attached to a stream"),
        );
    }
    readable::cancel(c, stream, error)
}

/// `destroy(error, callback)` of a Node stream over a reader and/or writer.
pub(super) fn node_destroy(
    c: &mut Context<'_>,
    state: RootId,
    error: RootId,
    callback: RootId,
) -> Done {
    let writer = get(c, state, WRITER)?;
    let reader = get(c, state, READER)?;
    let has_writer = !is_undefined(c, writer);
    let has_reader = !is_undefined(c, reader);
    let writable_closed = !has_writer || flag(c, state, WRITABLE_CLOSED)?;
    let readable_closed = !has_reader || flag(c, state, READABLE_CLOSED)?;
    if writable_closed && readable_closed {
        return invoke_callback(c, state, callback, error, true);
    }
    let mut pending = Vec::new();
    if !writable_closed {
        pending.push(end_writable_side(c, state, error, has_reader)?);
    }
    if !readable_closed {
        pending.push(end_readable_side(c, state, error)?);
    }
    let captures = record(c, &[CALLBACK, ERROR], &[callback, error])?;
    let remaining = c.number(pending.len() as f64);
    put(c, captures, "remaining", remaining)?;
    for promise in pending {
        react(
            c,
            promise,
            Member::NodeDestroyDone,
            Member::NodeDestroyDone,
            &[state, captures],
        )?;
    }
    Ok(())
}
