//! Readers: `readableStreamReaderGenericInitialize`, the default and BYOB readers, their release
//! and reads, and their class members.

use super::*;
use crate::modules::node_errors_shared_vm::ensure;

/// `readableStreamReaderGenericInitialize(reader, stream)` for a new reader of `brand`,
/// after the lock check.
pub(super) fn initialize_reader(
    c: &mut Context<'_>,
    object: RootId,
    brand: Brand,
    stream_object: RootId,
) -> Outcome {
    let stream = this_or_argument(c, stream_object)?;
    if is_locked(c, stream)? {
        return Err(throw(c, WebError::InvalidState("ReadableStream is locked")));
    }
    if brand == Brand::ByobReader {
        require_byte_stream(c, stream, stream_object)?;
    }
    let requests = list::new(c)?;
    let closed = initial_closed(c, stream)?;
    let state = record(
        c,
        &[SELF, STREAM, CLOSED, REQUESTS],
        &[object, stream, closed, requests],
    )?;
    attach(c, object, brand, state)?;
    put(c, stream, READER, object)?;
    Ok(state)
}

/// A BYOB reader reads only a byte stream.
fn require_byte_stream(c: &mut Context<'_>, stream: RootId, stream_object: RootId) -> Done {
    let controller = get(c, stream, CONTROLLER)?;
    ensure(!flag(c, controller, byte::field::BYTE)?, || {
        throw(
            c,
            WebError::ArgValueBecause("stream", stream_object, "must be a byte stream"),
        )
    })?;
    Ok(())
}

/// A new reader's `closed` promise: pending while the stream is readable, settled otherwise.
fn initial_closed(c: &mut Context<'_>, stream: RootId) -> Outcome {
    match state(c, stream)? {
        State::Readable => deferred(c),
        State::Closed => resolved_undefined(c),
        State::Errored => {
            let error = get(c, stream, STORED_ERROR)?;
            let promise = rejected(c, error)?;
            mark_handled(c, promise)?;
            Ok(promise)
        }
    }
}
fn this_or_argument(c: &mut Context<'_>, stream: RootId) -> Outcome {
    match state_of(c, stream, Brand::ReadableStream)? {
        Some(state) => Ok(state),
        None => Err(throw(
            c,
            WebError::ArgType("stream", "ReadableStream", stream),
        )),
    }
}

/// `new ReadableStreamDefaultReader(stream)` from the module.
pub(crate) fn default_reader(c: &mut Context<'_>, stream: RootId) -> Outcome {
    new_reader(c, stream, Brand::DefaultReader)
}

/// `new ReadableStreamBYOBReader(stream)` from the module.
pub(crate) fn byob_reader(c: &mut Context<'_>, stream: RootId) -> Outcome {
    new_reader(c, stream, Brand::ByobReader)
}

/// A reader of `brand` over `stream`, its prototype taken from the module's classes.
fn new_reader(c: &mut Context<'_>, stream: RootId, brand: Brand) -> Outcome {
    let prototype_holder = classes(c)?;
    let class = get(c, prototype_holder, brand.name())?;
    let prototype = get(c, class, "prototype")?;
    let object = c.object_rooted()?;
    c.set_prototype_rooted(object, prototype)?;
    let stream_object = get(c, stream, SELF)?;
    initialize_reader(c, object, brand, stream_object)?;
    Ok(object)
}

pub(crate) fn construct_byob_reader(c: &mut Context<'_>, this: RootId, stream: RootId) -> Done {
    initialize_reader(c, this, Brand::ByobReader, stream).map(drop)
}

/// `readableStreamReaderGenericRelease(reader)`.
pub(crate) fn generic_release(c: &mut Context<'_>, reader: RootId) -> Done {
    let stream = get(c, reader, STREAM)?;
    let released = released_error(c, key::READER_RELEASED, "Reader released")?;
    if state(c, stream)? == State::Readable {
        let closed = get(c, reader, CLOSED)?;
        fail(c, closed, released)?;
    } else {
        let closed = rejected(c, released)?;
        put(c, reader, CLOSED, closed)?;
    }
    let closed = get(c, reader, CLOSED)?;
    mark_handled(c, closed)?;
    let controller = get(c, stream, CONTROLLER)?;
    if flag(c, controller, byte::field::BYTE)? {
        byte::release_steps(c, controller)?;
    }
    let undefined = c.undefined();
    put(c, stream, READER, undefined)?;
    put(c, reader, STREAM, undefined)
}

/// `readableStreamDefaultReaderRelease` and `readableStreamBYOBReaderRelease`: release,
/// then fail the queued requests.
pub(crate) fn reader_release(c: &mut Context<'_>, reader: RootId) -> Done {
    generic_release(c, reader)?;
    let releasing = released_error(c, key::READER_RELEASING, "Releasing reader")?;
    let requests = get(c, reader, REQUESTS)?;
    for request in list::drain(c, requests)? {
        error_steps(c, request, releasing)?;
    }
    Ok(())
}

/// `readableStreamDefaultReaderRead(reader, request)`.
pub(crate) fn default_reader_read(c: &mut Context<'_>, reader: RootId, request: RootId) -> Done {
    let stream = get(c, reader, STREAM)?;
    put_flag(c, stream, DISTURBED, true)?;
    match state(c, stream)? {
        State::Closed => {
            let undefined = c.undefined();
            close_steps(c, request, undefined)
        }
        State::Errored => {
            let error = get(c, stream, STORED_ERROR)?;
            error_steps(c, request, error)
        }
        State::Readable => {
            let controller = get(c, stream, CONTROLLER)?;
            if flag(c, controller, byte::field::BYTE)? {
                byte::pull_steps(c, controller, request)
            } else {
                default_pull_steps(c, controller, request)
            }
        }
    }
}

/// `ReadableStream.prototype.getReader().read()`: a default read queued on the reader's stream.
pub(super) fn reader_read(c: &mut Context<'_>, this: RootId) -> Outcome {
    let Some(reader) = state_of(c, this, Brand::DefaultReader)? else {
        return rejected_with(c, WebError::InvalidThis(Brand::DefaultReader.name()));
    };
    let stream = get(c, reader, STREAM)?;
    if is_undefined(c, stream) {
        return rejected_with(
            c,
            WebError::InvalidState("The reader is not attached to a stream"),
        );
    }
    let promise = deferred(c)?;
    let request = new_request(c, ReadSteps::Default, &[PROMISE, KIND], &[promise])?;
    default_reader_read(c, reader, request)?;
    Ok(promise)
}

/// A host consumer's read on `reader` (a default reader's internal slots): `chunk`,
/// `close` and `error` are called with the outcome.
pub(crate) fn read_with(
    c: &mut Context<'_>,
    reader: RootId,
    chunk: RootId,
    close: RootId,
    error: RootId,
) -> Done {
    let request = new_request(
        c,
        ReadSteps::Hook,
        &[request::CHUNK, request::CLOSE, request::ERROR, KIND],
        &[chunk, close, error],
    )?;
    default_reader_read(c, reader, request)
}

/// The shared `closed`, `cancel` and `releaseLock` members of both readers.
pub(crate) fn reader_closed(c: &mut Context<'_>, this: RootId, brand: Brand) -> Outcome {
    match state_of(c, this, brand)? {
        Some(reader) => get(c, reader, CLOSED),
        None => rejected_with(c, WebError::InvalidThis(brand.name())),
    }
}

pub(crate) fn reader_cancel(
    c: &mut Context<'_>,
    this: RootId,
    brand: Brand,
    reason: RootId,
) -> Outcome {
    let Some(reader) = state_of(c, this, brand)? else {
        return rejected_with(c, WebError::InvalidThis(brand.name()));
    };
    let stream = get(c, reader, STREAM)?;
    if is_undefined(c, stream) {
        return rejected_with(
            c,
            WebError::InvalidState("The reader is not attached to a stream"),
        );
    }
    cancel(c, stream, reason)
}

pub(crate) fn reader_release_lock(c: &mut Context<'_>, this: RootId, brand: Brand) -> Outcome {
    let reader = this_state(c, this, brand)?;
    let stream = get(c, reader, STREAM)?;
    if !is_undefined(c, stream) {
        reader_release(c, reader)?;
    }
    Ok(c.undefined())
}

pub(crate) fn reader_inspect(
    c: &mut Context<'_>,
    this: RootId,
    brand: Brand,
    names: &'static [&'static str],
    args: &[RootId],
) -> Outcome {
    let reader = this_state(c, this, brand)?;
    let stream = get(c, reader, STREAM)?;
    let stream = if is_undefined(c, stream) {
        stream
    } else {
        get(c, stream, SELF)?
    };
    let requests = get(c, reader, REQUESTS)?;
    let count = list::len(c, requests)?;
    let count = c.number(count as f64);
    let closed = get(c, reader, CLOSED)?;
    let data = literal(c, names, &[stream, count, closed])?;
    custom_inspect(c, this, brand.name(), data, args)
}
