//! `stream/consumers` (lib/stream/consumers.js): collect an async iterable (a web or Node
//! stream, an async generator or any iterable) into a Blob, an ArrayBuffer, a Buffer,
//! bytes, a string or parsed JSON. Each consumer is Node's `for await` loop as a state
//! machine: one step per `next()` result, the iterator closed when a chunk fails.

use crate::modules::host_members::{captured, current, members};
use crate::modules::js::{arg, get, is_nullish, put, Context, Outcome};
use crate::modules::js::resolved;
use crate::modules::webstreams_shared_vm::{deferred, literal, record, upon};
use quench_runtime::{RootId, RootedError, ValueType};

members!(
    Member,
    "streamConsumers",
    [
        ArrayBuffer,
        Blob,
        Buffer,
        Bytes,
        Json,
        Text,
        Stepped,
        SyncValue,
        Failed,
        Packaged,
    ]
);

/// What a consumer makes, in the module's export order.
const CONSUMERS: [(&str, Member); 6] = [
    ("arrayBuffer", Member::ArrayBuffer),
    ("blob", Member::Blob),
    ("buffer", Member::Buffer),
    ("bytes", Member::Bytes),
    ("text", Member::Text),
    ("json", Member::Json),
];

const NOT_ASYNC_ITERABLE: &str = "stream is not async iterable";

/// A consumption's state.
mod field {
    pub(crate) use crate::modules::keys::CHUNKS;
    pub(crate) use crate::modules::keys::ITERATOR;
    pub(crate) use crate::modules::keys::KIND;
    pub(crate) use crate::modules::keys::NEXT;
    pub(crate) use crate::modules::keys::PROMISE;
    pub(crate) use crate::modules::keys::SYNC;
    pub(super) const TEXT: &str = "text";
    pub(super) const DECODER: &str = "decoder";
}
use field::*;

pub(crate) fn module(c: &mut Context<'_>) -> Outcome {
    let module = c.object_rooted()?;
    for (name, member) in CONSUMERS {
        let function = crate::modules::webstreams_shared_vm::method_function(c, member, name, 1)?;
        put(c, module, name, function)?;
    }
    Ok(module)
}

fn kind_index(member: Member) -> f64 {
    CONSUMERS
        .iter()
        .position(|(_, candidate)| *candidate == member)
        .unwrap_or(0) as f64
}

fn kind_of(c: &mut Context<'_>, state: RootId) -> Result<Member, RootedError> {
    let index = crate::modules::webstreams_shared_vm::num(c, state, KIND)? as usize;
    Ok(CONSUMERS[index].1)
}

fn symbol(c: &mut Context<'_>, name: &str) -> Outcome {
    let global = c.global_root()?;
    let symbol = get(c, global, "Symbol")?;
    get(c, symbol, name)
}

/// Starts the `for await` over `stream` for the consumer `member`.
fn consume(c: &mut Context<'_>, member: Member, stream: RootId) -> Outcome {
    let promise = deferred(c)?;
    match crate::modules::webstreams_shared_vm::attempt(begin(c, member, stream, promise))? {
        Ok(()) => {}
        Err(error) => c.reject_promise_rooted(promise, error)?,
    }
    Ok(promise)
}

/// V8 names the operand by its source text, Node's parameter `stream`.
fn not_async_iterable(c: &mut Context<'_>) -> RootedError {
    match c.type_error_rooted(NOT_ASYNC_ITERABLE) {
        Ok(error) => c.throw(error),
        Err(error) => error,
    }
}

/// The stream's `Symbol.asyncIterator` method, or its `Symbol.iterator` one (`true`).
fn iteration_method(c: &mut Context<'_>, stream: RootId) -> Result<(RootId, bool), RootedError> {
    if is_nullish(c, stream) {
        return Err(not_async_iterable(c));
    }
    let async_key = symbol(c, "asyncIterator")?;
    let method = c.get_property_rooted(stream, async_key)?;
    if !is_nullish(c, method) {
        return Ok((method, false));
    }
    let sync_key = symbol(c, "iterator")?;
    let method = c.get_property_rooted(stream, sync_key)?;
    if !c.is_callable_rooted(method)? {
        return Err(not_async_iterable(c));
    }
    Ok((method, true))
}

/// `method` called on `stream`: the iterator, an object.
fn iterator_of(c: &mut Context<'_>, stream: RootId, method: RootId) -> Outcome {
    let iterator = c.call_rooted(method, stream, &[])?;
    if !c.is_object_rooted(iterator)? {
        let error =
            c.type_error_rooted("Result of the Symbol.asyncIterator method is not an object")?;
        return Err(c.throw(error));
    }
    Ok(iterator)
}

fn begin(
    c: &mut Context<'_>,
    member: Member,
    stream: RootId,
    promise: RootId,
) -> Result<(), RootedError> {
    let (method, sync) = iteration_method(c, stream)?;
    let iterator = iterator_of(c, stream, method)?;
    let state = new_state(c, member, promise, iterator, sync)?;
    if decodes_text(member) {
        attach_decoder(c, state)?;
    }
    step(c, state)
}

/// The consumption's record: its promise, iterator, `next`, chunks and text so far.
fn new_state(
    c: &mut Context<'_>,
    member: Member,
    promise: RootId,
    iterator: RootId,
    sync: bool,
) -> Outcome {
    let next = get(c, iterator, "next")?;
    let sync = c.boolean(sync);
    let kind = c.number(kind_index(member));
    let chunks = c.array_rooted(&[])?;
    let text = c.string_rooted("");
    record(
        c,
        &[PROMISE, ITERATOR, NEXT, SYNC, KIND, CHUNKS, TEXT],
        &[promise, iterator, next, sync, kind, chunks, text],
    )
}

/// The `TextDecoder` that decodes the chunks of a text or JSON consumption.
fn attach_decoder(c: &mut Context<'_>, state: RootId) -> Result<(), RootedError> {
    let global = c.global_root()?;
    // A lazy global read by name: its initializer is linked with this read.
    let _ = crate::host::shared_vm::operation!("textDecoderInitialize");
    let decoder = get(c, global, "TextDecoder")?;
    let decoder = c.construct_rooted(decoder, decoder, &[])?;
    put(c, state, DECODER, decoder)
}

/// One `await iterator.next()`.
fn step(c: &mut Context<'_>, state: RootId) -> Result<(), RootedError> {
    let iterator = get(c, state, ITERATOR)?;
    let next = get(c, state, NEXT)?;
    let result = c.call_rooted(next, iterator, &[])?;
    if crate::modules::webstreams_shared_vm::flag(c, state, SYNC)? {
        return step_sync(c, state, result);
    }
    let result = resolved(c, result)?;
    upon(
        c,
        result,
        Some(Member::Stepped),
        Some(Member::Failed),
        &[state],
    )?;
    Ok(())
}

/// A step over a sync iterator: its result is an object whose value is awaited.
fn step_sync(c: &mut Context<'_>, state: RootId, result: RootId) -> Result<(), RootedError> {
    if !c.is_object_rooted(result)? {
        let error = c.type_error_rooted("Iterator result is not an object")?;
        return Err(c.throw(error));
    }
    let done = get(c, result, "done")?;
    let value = get(c, result, "value")?;
    let value = resolved(c, value)?;
    upon(
        c,
        value,
        Some(Member::SyncValue),
        Some(Member::Failed),
        &[state, done],
    )?;
    Ok(())
}

fn fail(c: &mut Context<'_>, state: RootId, error: RootId) -> Result<(), RootedError> {
    let promise = get(c, state, PROMISE)?;
    crate::modules::js::fail(c, promise, error)
}

/// The loop body for one chunk; a failure closes the iterator and rejects.
fn chunk(c: &mut Context<'_>, state: RootId, value: RootId) -> Result<(), RootedError> {
    let accepted = crate::modules::webstreams_shared_vm::attempt(accept_chunk(c, state, value))?;
    match accepted {
        Ok(()) => step(c, state),
        Err(error) => {
            let iterator = get(c, state, ITERATOR)?;
            let close = get(c, iterator, "return")?;
            if c.is_callable_rooted(close)? {
                let _ = crate::modules::webstreams_shared_vm::attempt(c.call_rooted(
                    close,
                    iterator,
                    &[],
                ))?;
            }
            fail(c, state, error)
        }
    }
}

/// Whether a consumer reads its chunks as decoded text (`text()`, `json()`) rather than bytes.
fn decodes_text(member: Member) -> bool {
    matches!(member, Member::Text | Member::Json)
}

fn accept_chunk(c: &mut Context<'_>, state: RootId, value: RootId) -> Result<(), RootedError> {
    if decodes_text(kind_of(c, state)?) {
        append_text(c, state, value)
    } else {
        append_chunk(c, state, value)
    }
}

fn append_chunk(c: &mut Context<'_>, state: RootId, value: RootId) -> Result<(), RootedError> {
    let chunks = get(c, state, CHUNKS)?;
    let mut values = c.array_like_values_rooted(chunks)?;
    values.push(value);
    let chunks = c.array_rooted(&values)?;
    put(c, state, CHUNKS, chunks)
}

fn append_text(c: &mut Context<'_>, state: RootId, value: RootId) -> Result<(), RootedError> {
    let text = get(c, state, TEXT)?;
    let mut text = c.to_string_code_units(text)?;
    if matches!(c.value_type_rooted(value), Some(ValueType::String)) {
        text.extend(c.to_string_code_units(value)?);
    } else {
        let decoded = decode_chunk(c, state, value)?;
        text.extend(c.to_string_code_units(decoded)?);
    }
    let text = c.string_units_rooted(&text);
    put(c, state, TEXT, text)
}

/// One chunk of bytes decoded in streaming mode.
fn decode_chunk(c: &mut Context<'_>, state: RootId, value: RootId) -> Outcome {
    let decoder = get(c, state, DECODER)?;
    let decode = get(c, decoder, "decode")?;
    let options = literal(c, &[], &[])?;
    let yes = c.boolean(true);
    put(c, options, "stream", yes)?;
    c.call_rooted(decode, decoder, &[value, options])
}

/// The loop ended: package what it gathered.
fn done(c: &mut Context<'_>, state: RootId) -> Result<(), RootedError> {
    let promise = get(c, state, PROMISE)?;
    match kind_of(c, state)? {
        Member::Text => {
            let text = decoded_text(c, state)?;
            c.resolve_promise_rooted(promise, text)
        }
        Member::Json => {
            let text = decoded_text(c, state)?;
            parse_json(c, promise, text)
        }
        kind => package_bytes(c, state, promise, kind),
    }
}

/// The text gathered so far, with the decoder's final bytes flushed.
fn decoded_text(c: &mut Context<'_>, state: RootId) -> Outcome {
    let text = get(c, state, TEXT)?;
    let mut units = c.to_string_code_units(text)?;
    let decoder = get(c, state, DECODER)?;
    let decode = get(c, decoder, "decode")?;
    let tail = c.call_rooted(decode, decoder, &[])?;
    units.extend(c.to_string_code_units(tail)?);
    Ok(c.string_units_rooted(&units))
}

/// `JSON.parse(text)`, resolving or rejecting `promise` with the outcome.
fn parse_json(c: &mut Context<'_>, promise: RootId, text: RootId) -> Result<(), RootedError> {
    let global = c.global_root()?;
    let json = get(c, global, "JSON")?;
    let parse = get(c, json, "parse")?;
    match crate::modules::webstreams_shared_vm::attempt(c.call_rooted(parse, json, &[text]))? {
        Ok(value) => c.resolve_promise_rooted(promise, value),
        Err(error) => c.reject_promise_rooted(promise, error),
    }
}

/// Blob, ArrayBuffer or Buffer: the gathered chunks as a Blob, then as what was asked.
fn package_bytes(
    c: &mut Context<'_>,
    state: RootId,
    promise: RootId,
    kind: Member,
) -> Result<(), RootedError> {
    let chunks = get(c, state, CHUNKS)?;
    let (blob_class, _) = crate::modules::blob_shared_vm::classes(c)?;
    let blob = match crate::modules::webstreams_shared_vm::attempt(c.construct_rooted(
        blob_class,
        blob_class,
        &[chunks],
    ))? {
        Ok(blob) => blob,
        Err(error) => return c.reject_promise_rooted(promise, error),
    };
    if kind == Member::Blob {
        return c.resolve_promise_rooted(promise, blob);
    }
    let array_buffer = get(c, blob, "arrayBuffer")?;
    let buffer = c.call_rooted(array_buffer, blob, &[])?;
    if kind == Member::ArrayBuffer {
        return c.resolve_promise_rooted(promise, buffer);
    }
    let packaged = upon(c, buffer, Some(Member::Packaged), None, &[state])?;
    c.resolve_promise_rooted(promise, packaged)
}

pub(crate) fn member(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let member: Member = current(c)?;
    let value = arg(c, args, 0);
    match member {
        Member::ArrayBuffer
        | Member::Blob
        | Member::Buffer
        | Member::Bytes
        | Member::Json
        | Member::Text => consume(c, member, value),
        Member::Stepped => stepped(c, value),
        Member::SyncValue => sync_value(c, value),
        Member::Failed => {
            let [state] = captured(c)?;
            fail(c, state, value)?;
            Ok(c.undefined())
        }
        Member::Packaged => packaged(c, value),
    }
}

/// A `next()` result of an async iterator: its chunk, or the end of the loop.
fn stepped(c: &mut Context<'_>, result: RootId) -> Outcome {
    let [state] = captured(c)?;
    if !c.is_object_rooted(result)? {
        let shown = c.to_string(result)?;
        let error = c.type_error_rooted(&format!("Iterator result {shown} is not an object"))?;
        fail(c, state, error)?;
        return Ok(c.undefined());
    }
    let finished = get(c, result, "done")?;
    if c.truthy_rooted(finished)? {
        done(c, state)?;
    } else {
        let chunk_value = get(c, result, "value")?;
        chunk(c, state, chunk_value)?;
    }
    Ok(c.undefined())
}

/// A value a sync iterator yielded, awaited: a chunk, or the end of the loop.
fn sync_value(c: &mut Context<'_>, value: RootId) -> Outcome {
    let [state, finished] = captured(c)?;
    if c.truthy_rooted(finished)? {
        done(c, state)?;
    } else {
        chunk(c, state, value)?;
    }
    Ok(c.undefined())
}

/// The bytes a Buffer consumption hands out: a view over the ArrayBuffer, as a Buffer.
fn packaged(c: &mut Context<'_>, value: RootId) -> Outcome {
    let [state] = captured(c)?;
    let is_buffer = kind_of(c, state)? == Member::Buffer;
    let length = crate::modules::webstreams_shared_vm::buffer_length(c, value);
    let view = crate::modules::webstreams_shared_vm::uint8_view(c, value, 0, length)?;
    if is_buffer {
        let fast = crate::modules::buffer_shared_vm::fast_buffer(c)?;
        let prototype = get(c, fast, "prototype")?;
        c.set_prototype_rooted(view, prototype)?;
    }
    Ok(view)
}
