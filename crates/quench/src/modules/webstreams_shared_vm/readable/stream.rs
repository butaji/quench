//! The stream: its state and locking, its queued requests, `cancel`, `close` and `error`, and
//! its constructor, `getReader` and inspection.

use super::*;
use crate::modules::event_target_shared_vm::{
    install_members, Attrs, DataValue, Key, Member as TableMember,
};

pub(crate) fn state(c: &mut Context<'_>, stream: RootId) -> Result<State, RootedError> {
    Ok(State::from(num(c, stream, STATE)?))
}
fn set_state(c: &mut Context<'_>, stream: RootId, state: State) -> Done {
    put_num(c, stream, STATE, state as usize as f64)
}

/// `createReadableStreamState()` on `object`, which becomes a ReadableStream.
pub(super) fn initialize_stream(c: &mut Context<'_>, object: RootId) -> Outcome {
    let closed = deferred(c)?;
    let state = record(c, &[SELF, CLOSED_PROMISE], &[object, closed])?;
    set_state(c, state, State::Readable)?;
    put_flag(c, state, DISTURBED, false)?;
    attach(c, object, Brand::ReadableStream, state)?;
    // `stream[kIsClosedPromise]`, which the stream utilities' `finished` reads.
    let holder = literal(c, &[PROMISE], &[closed])?;
    let key = intrinsic(c, key::IS_CLOSED)?;
    install_members(
        c,
        object,
        &[TableMember::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[holder],
    )?;
    Ok(state)
}

pub(super) fn set_error_function(c: &mut Context<'_>, object: RootId, function: RootId) -> Done {
    let key = intrinsic(c, key::ERROR_FUNCTION)?;
    install_members(
        c,
        object,
        &[TableMember::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[function],
    )?;
    Ok(())
}

pub(crate) fn is_locked(c: &mut Context<'_>, stream: RootId) -> Result<bool, RootedError> {
    let reader = get(c, stream, READER)?;
    Ok(!is_undefined(c, reader))
}

/// The reader's internal slots when the stream has a reader of `brand`.
fn reader_of(
    c: &mut Context<'_>,
    stream: RootId,
    brand: Brand,
) -> Result<Option<RootId>, RootedError> {
    let reader = get(c, stream, READER)?;
    if is_undefined(c, reader) {
        return Ok(None);
    }
    state_of(c, reader, brand)
}

pub(crate) fn has_default_reader(c: &mut Context<'_>, stream: RootId) -> Result<bool, RootedError> {
    Ok(reader_of(c, stream, Brand::DefaultReader)?.is_some())
}

pub(crate) fn has_byob_reader(c: &mut Context<'_>, stream: RootId) -> Result<bool, RootedError> {
    Ok(reader_of(c, stream, Brand::ByobReader)?.is_some())
}

/// The number of requests queued on the stream's reader.
pub(crate) fn queued_requests(c: &mut Context<'_>, stream: RootId) -> Result<usize, RootedError> {
    let reader = get(c, stream, READER)?;
    if is_undefined(c, reader) {
        return Ok(0);
    }
    let reader = slots(c, reader)?;
    let requests = get(c, reader, REQUESTS)?;
    list::len(c, requests)
}

pub(crate) fn add_request(c: &mut Context<'_>, stream: RootId, request: RootId) -> Done {
    let reader = get(c, stream, READER)?;
    let reader = slots(c, reader)?;
    let requests = get(c, reader, REQUESTS)?;
    list::push(c, requests, request)
}

/// What a read request receives: a chunk, or the end of the stream.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fulfillment {
    Chunk,
    End,
}

/// `readableStreamFulfillReadRequest` and `readableStreamFulfillReadIntoRequest`.
pub(crate) fn fulfill_request(
    c: &mut Context<'_>,
    stream: RootId,
    chunk: RootId,
    fulfillment: Fulfillment,
) -> Done {
    let reader = get(c, stream, READER)?;
    let reader = slots(c, reader)?;
    let requests = get(c, reader, REQUESTS)?;
    let request = list::shift(c, requests)?;
    match fulfillment {
        Fulfillment::End => close_steps(c, request, chunk),
        Fulfillment::Chunk => chunk_steps(c, request, chunk),
    }
}

/// `readableStreamCancel(stream, reason)`.
pub(crate) fn cancel(c: &mut Context<'_>, stream: RootId, reason: RootId) -> Outcome {
    put_flag(c, stream, DISTURBED, true)?;
    match state(c, stream)? {
        State::Closed => return resolved_undefined(c),
        State::Errored => {
            let error = get(c, stream, STORED_ERROR)?;
            return rejected(c, error);
        }
        State::Readable => {}
    }
    close(c, stream)?;
    if let Some(reader) = reader_of(c, stream, Brand::ByobReader)? {
        let requests = get(c, reader, REQUESTS)?;
        let undefined = c.undefined();
        for request in list::drain(c, requests)? {
            close_steps(c, request, undefined)?;
        }
    }
    let controller = get(c, stream, CONTROLLER)?;
    let result = if flag(c, controller, byte::field::BYTE)? {
        byte::cancel_steps(c, controller, reason)?
    } else {
        default_cancel_steps(c, controller, reason)?
    };
    upon(c, result, Some(Member::Ignore), None, &[])
}

/// `readableStreamClose(stream)`.
pub(crate) fn close(c: &mut Context<'_>, stream: RootId) -> Done {
    set_state(c, stream, State::Closed)?;
    let closed = get(c, stream, CLOSED_PROMISE)?;
    settle_undefined(c, closed)?;
    let reader = get(c, stream, READER)?;
    if is_undefined(c, reader) {
        return Ok(());
    }
    let reader_state = slots(c, reader)?;
    let promise = get(c, reader_state, CLOSED)?;
    settle_undefined(c, promise)?;
    if has_default_reader(c, stream)? {
        let requests = get(c, reader_state, REQUESTS)?;
        let undefined = c.undefined();
        for request in list::drain(c, requests)? {
            close_steps(c, request, undefined)?;
        }
    }
    Ok(())
}

/// `readableStreamError(stream, error)`.
pub(crate) fn error(c: &mut Context<'_>, stream: RootId, error: RootId) -> Done {
    set_state(c, stream, State::Errored)?;
    put(c, stream, STORED_ERROR, error)?;
    let closed = get(c, stream, CLOSED_PROMISE)?;
    mark_handled(c, closed)?;
    fail(c, closed, error)?;
    let reader = get(c, stream, READER)?;
    if is_undefined(c, reader) {
        return Ok(());
    }
    let reader_state = slots(c, reader)?;
    let promise = get(c, reader_state, CLOSED)?;
    mark_handled(c, promise)?;
    fail(c, promise, error)?;
    let requests = get(c, reader_state, REQUESTS)?;
    for request in list::drain(c, requests)? {
        error_steps(c, request, error)?;
    }
    Ok(())
}

pub(super) fn construct(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let source = dictionary(c, args, 0, "source", Dictionary::Objects)?;
    let strategy = dictionary(c, args, 1, "strategy", Dictionary::ObjectsAndNull)?;
    let stream = initialize_stream(c, this)?;
    let nop = function(c, Member::Nop, "", &[])?;
    set_error_function(c, this, nop)?;
    let size = optional(c, strategy, SIZE)?;
    let high_water = optional(c, strategy, HIGH_WATER_MARK)?;
    let kind = optional(c, source, "type")?;
    let kind_text = c.to_string(kind)?;
    if kind_text == "bytes" {
        setup_byte_source(c, stream, source, size, high_water)?;
    } else {
        setup_default_source(c, stream, source, kind, size, high_water)?;
    }
    Ok(c.undefined())
}

/// A `bytes` source's controller, which takes no size strategy.
fn setup_byte_source(
    c: &mut Context<'_>,
    stream: RootId,
    source: RootId,
    size: RootId,
    high_water: RootId,
) -> Done {
    if !is_undefined(c, size) {
        return Err(throw(c, WebError::ArgValueRange("strategy.size", size)));
    }
    let mark = high_water_mark(c, high_water, 0.0)?;
    byte::setup_from_source(c, stream, source, mark)
}

/// A default source's controller: its pull and cancel algorithms, and its `start` run on it.
fn setup_default_source(
    c: &mut Context<'_>,
    stream: RootId,
    source: RootId,
    kind: RootId,
    size: RootId,
    high_water: RootId,
) -> Done {
    if !is_undefined(c, kind) {
        return Err(throw(c, WebError::ArgValue("source.type", kind)));
    }
    let mark = high_water_mark(c, high_water, 1.0)?;
    let size = size_algorithm(c, size)?;
    let start = optional(c, source, "start")?;
    let pull = source_callback(c, source, PULL, "source.pull")?;
    let cancel = source_callback(c, source, CANCEL, "source.cancel")?;
    let algorithms = [(PULL, pull), (CANCEL, cancel), (algorithm::SOURCE, source)];
    setup_default_controller(
        c,
        stream,
        &algorithms,
        false,
        mark,
        size,
        |c, controller| {
            if c.truthy_rooted(start)? {
                c.call_rooted(start, source, &[controller])
            } else {
                Ok(c.undefined())
            }
        },
    )?;
    Ok(())
}

/// A source's algorithm `member`, or `undefined` when the source is nullish.
fn source_callback(c: &mut Context<'_>, source: RootId, member: &str, name: &str) -> Outcome {
    if is_nullish(c, source) {
        Ok(c.undefined())
    } else {
        callback(c, source, member, name)
    }
}

pub(super) fn stream_of(c: &mut Context<'_>, this: RootId) -> Outcome {
    this_state(c, this, Brand::ReadableStream)
}

pub(super) fn get_reader(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let stream = stream_of(c, this)?;
    let options = dictionary(c, args, 0, "options", Dictionary::ObjectsAndNull)?;
    let mode = optional(c, options, "mode")?;
    if is_undefined(c, mode) {
        return default_reader(c, stream);
    }
    if c.to_string(mode)? != "byob" {
        return Err(throw(c, WebError::ArgValue("options.mode", mode)));
    }
    byob_reader(c, stream)
}

pub(super) fn inspect(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let stream = stream_of(c, this)?;
    let locked = is_locked(c, stream)?;
    let locked = c.boolean(locked);
    let state = state(c, stream)?.name();
    let state = c.string_rooted(state);
    let controller = get(c, stream, CONTROLLER)?;
    let byob = !is_undefined(c, controller) && flag(c, controller, byte::field::BYTE)?;
    let byob = c.boolean(byob);
    let data = literal(
        c,
        &["locked", "state", "supportsBYOB"],
        &[locked, state, byob],
    )?;
    custom_inspect(c, this, Brand::ReadableStream.name(), data, args)
}
