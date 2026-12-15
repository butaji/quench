//! Web-to-Node conversions: `Readable.fromWeb`, `Writable.fromWeb` and `Duplex.fromWeb`,
//! with the option and argument checks they share.
use super::*;
use crate::modules::util_shared_vm::validate_boolean;

pub(super) fn member(c: &mut Context<'_>, member: Member, args: &[RootId]) -> Outcome {
    match member {
        Member::ReadableFromWeb => node_readable_from_web(c, args),
        Member::WritableFromWeb => node_writable_from_web(c, args),
        Member::ReadableToWeb
        | Member::WritableToWeb
        | Member::DuplexToWeb
        | Member::DuplexFromWeb
        | Member::SourceStart
        | Member::SourcePull
        | Member::SourceCancel
        | Member::SourceData
        | Member::SourceFinished
        | Member::SinkStart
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
        | Member::PumpAbortFailed => duplex_from_pair(c, args),
    }
}

/// An option of `options`, or `default` when it is `undefined`.
fn option_or(c: &mut Context<'_>, options: RootId, name: &str, default: bool) -> Outcome {
    let value = get(c, options, name)?;
    Ok(if is_undefined(c, value) {
        c.boolean(default)
    } else {
        value
    })
}

fn validate_encoding(c: &mut Context<'_>, encoding: RootId) -> Done {
    if is_undefined(c, encoding) {
        return Ok(());
    }
    let buffer = super::super::intrinsic(c, super::super::key::BUFFER)?;
    let valid = call(c, buffer, "isEncoding", &[encoding])?;
    if c.truthy_rooted(valid)? {
        return Ok(());
    }
    // Node passes the arguments the other way around.
    let name = c.to_string(encoding)?;
    let label = c.string_rooted("options.encoding");
    Err(throw(c, WebError::ArgValue(&name, label)))
}

/// The options a Node stream wrapping a web stream is constructed with.
fn node_options(
    c: &mut Context<'_>,
    state: RootId,
    options: RootId,
    names: &'static [&'static str],
    values: &[RootId],
    handlers: &[(&str, Member)],
) -> Outcome {
    let object = literal(c, names, values)?;
    for name in ["highWaterMark", "signal"] {
        let value = get(c, options, name)?;
        put(c, object, name, value)?;
    }
    for &(name, member) in handlers {
        let handler = function(c, member, name, &[state])?;
        put(c, object, name, handler)?;
    }
    Ok(object)
}

fn options_object(c: &mut Context<'_>, args: &[RootId], index: usize) -> Outcome {
    let options = arg(c, args, index);
    if is_undefined(c, options) {
        return c.object_rooted();
    }
    super::super::validate_dictionary(c, options, "options", super::super::Dictionary::Plain)?;
    Ok(options)
}

/// The web stream `web` as `brand`, or the `ArgType` error naming it as `name`.
fn web_stream_arg(
    c: &mut Context<'_>,
    web: RootId,
    brand: Brand,
    name: &str,
) -> Result<RootId, RootedError> {
    match state_of(c, web, brand)? {
        Some(stream) => Ok(stream),
        None => Err(throw(c, WebError::ArgType(name, brand.name(), web))),
    }
}

/// The `true` of a `objectMode` that is a boolean `true`, as the flag records it.
fn object_mode_flag(c: &mut Context<'_>, object_mode: RootId) -> bool {
    c.rooted_value(object_mode).and_then(|v| v.as_bool()) == Some(true)
}

/// `newStreamReadableFromReadableStream(readableStream, options)`.
fn node_readable_from_web(c: &mut Context<'_>, args: &[RootId]) -> Outcome {
    let web = arg(c, args, 0);
    let stream = web_stream_arg(c, web, Brand::ReadableStream, "readableStream")?;
    let options = options_object(c, args, 1)?;
    let encoding = get(c, options, "encoding")?;
    let object_mode = option_or(c, options, "objectMode", false)?;
    validate_encoding(c, encoding)?;
    validate_boolean(c, object_mode, "options.objectMode")?;
    let reader = readable::default_reader(c, stream)?;
    let reader = slots(c, reader)?;
    let state = record(c, &[READER], &[reader])?;
    put_flag(c, state, READABLE_CLOSED, false)?;
    let node_options = node_options(
        c,
        state,
        options,
        &["objectMode", "encoding"],
        &[object_mode, encoding],
        &[("read", Member::NodeRead), ("destroy", Member::NodeDestroy)],
    )?;
    let readable_class = class(c, "Readable")?;
    let node = c.construct_rooted(readable_class, readable_class, &[node_options])?;
    put(c, state, NODE, node)?;
    watch_reader(c, state, reader)?;
    Ok(node)
}

fn watch_reader(c: &mut Context<'_>, state: RootId, reader: RootId) -> Done {
    let closed = get(c, reader, CLOSED)?;
    let fulfilled = function(c, Member::NodeReaderClosed, "", &[state])?;
    let rejected = function(c, Member::NodeReaderFailed, "", &[state])?;
    then(c, closed, fulfilled, rejected).map(drop)
}

fn watch_writer(c: &mut Context<'_>, state: RootId, writer: RootId) -> Done {
    let closed = get(c, writer, CLOSED)?;
    let fulfilled = function(c, Member::NodeWriterClosed, "", &[state])?;
    let rejected = function(c, Member::NodeWriterFailed, "", &[state])?;
    then(c, closed, fulfilled, rejected).map(drop)
}

/// `newStreamWritableFromWritableStream(writableStream, options)`.
fn node_writable_from_web(c: &mut Context<'_>, args: &[RootId]) -> Outcome {
    let web = arg(c, args, 0);
    let stream = web_stream_arg(c, web, Brand::WritableStream, "writableStream")?;
    let options = options_object(c, args, 1)?;
    let decode_strings = option_or(c, options, "decodeStrings", true)?;
    let object_mode = option_or(c, options, "objectMode", false)?;
    validate_boolean(c, object_mode, "options.objectMode")?;
    validate_boolean(c, decode_strings, "options.decodeStrings")?;
    let writer = writable::writer(c, stream)?;
    let state = record(c, &[WRITER], &[writer])?;
    put_flag(c, state, WRITABLE_CLOSED, false)?;
    let object_mode_on = object_mode_flag(c, object_mode);
    put_flag(c, state, OBJECT_MODE, object_mode_on)?;
    let decode = c.truthy_rooted(decode_strings)?;
    put_flag(c, state, DECODE_STRINGS, decode)?;
    let node_options = node_options(
        c,
        state,
        options,
        &["objectMode", "decodeStrings"],
        &[object_mode, decode_strings],
        &[
            ("writev", Member::NodeWritev),
            ("write", Member::NodeWrite),
            ("destroy", Member::NodeDestroy),
            ("final", Member::NodeFinal),
        ],
    )?;
    let writable_class = class(c, "Writable")?;
    let node = c.construct_rooted(writable_class, writable_class, &[node_options])?;
    put(c, state, NODE, node)?;
    watch_writer(c, state, writer)?;
    Ok(node)
}

/// The `readable` and `writable` web streams of a pair.
fn pair_streams(c: &mut Context<'_>, pair: RootId) -> Result<(RootId, RootId), RootedError> {
    let readable_web = get(c, pair, "readable")?;
    let writable_web = get(c, pair, "writable")?;
    let readable = web_stream_arg(c, readable_web, Brand::ReadableStream, "pair.readable")?;
    let writable = web_stream_arg(c, writable_web, Brand::WritableStream, "pair.writable")?;
    Ok((readable, writable))
}

/// `newStreamDuplexFromReadableWritablePair(pair, options)`.
fn duplex_from_pair(c: &mut Context<'_>, args: &[RootId]) -> Outcome {
    let pair = arg(c, args, 0);
    let pair = if is_undefined(c, pair) {
        c.object_rooted()?
    } else {
        pair
    };
    super::super::validate_dictionary(c, pair, "pair", super::super::Dictionary::Plain)?;
    let (readable_stream, writable_stream) = pair_streams(c, pair)?;
    let options = options_object(c, args, 1)?;
    let allow_half_open = option_or(c, options, "allowHalfOpen", false)?;
    let object_mode = option_or(c, options, "objectMode", false)?;
    let encoding = get(c, options, "encoding")?;
    let decode_strings = option_or(c, options, "decodeStrings", true)?;
    validate_boolean(c, object_mode, "options.objectMode")?;
    validate_encoding(c, encoding)?;
    let writer = writable::writer(c, writable_stream)?;
    let reader = readable::default_reader(c, readable_stream)?;
    let reader = slots(c, reader)?;
    let state = record(c, &[WRITER, READER], &[writer, reader])?;
    put_flag(c, state, WRITABLE_CLOSED, false)?;
    put_flag(c, state, READABLE_CLOSED, false)?;
    let object_mode_on = object_mode_flag(c, object_mode);
    put_flag(c, state, OBJECT_MODE, object_mode_on)?;
    let decode = c.truthy_rooted(decode_strings)?;
    put_flag(c, state, DECODE_STRINGS, decode)?;
    let node = duplex_node(
        c,
        state,
        options,
        &[allow_half_open, object_mode, encoding, decode_strings],
    )?;
    put(c, state, NODE, node)?;
    watch_writer(c, state, writer)?;
    watch_reader(c, state, reader)?;
    Ok(node)
}

/// The `Duplex` a pair is wrapped in, constructed with the pair's options.
fn duplex_node(c: &mut Context<'_>, state: RootId, options: RootId, values: &[RootId]) -> Outcome {
    let node_options = node_options(
        c,
        state,
        options,
        &["allowHalfOpen", "objectMode", "encoding", "decodeStrings"],
        values,
        &[
            ("writev", Member::NodeWritev),
            ("write", Member::NodeWrite),
            ("final", Member::NodeFinal),
            ("read", Member::NodeRead),
            ("destroy", Member::NodeDestroy),
        ],
    )?;
    let duplex_class = class(c, "Duplex")?;
    c.construct_rooted(duplex_class, duplex_class, &[node_options])
}
