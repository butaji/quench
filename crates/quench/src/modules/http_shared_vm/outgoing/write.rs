//! The write path: a message's chunks and raw data, buffered until its socket is assigned or
//! sent to it, the output flush, and the writing members the `Member` dispatch routes here.

use super::end::end;
use super::flush::{flush_member, flush_output};
use super::*;
use crate::modules::js::WRITE_CALLBACK_ARG;
use crate::modules::keys::CRLF;
use crate::modules::node_errors_shared_vm::{ErrorClass, throw_coded};
use crate::modules::stream_shared_vm::errors::{self, StreamError};
use quench_runtime::BuiltinBrand;

/// The `(chunk, encoding, callback)` a write call carries, each `undefined` where absent.
pub(super) fn write_arguments(c: &mut Context<'_>, args: &[RootId]) -> (RootId, RootId, RootId) {
    (
        arg(c, args, 0),
        arg(c, args, 1),
        arg(c, args, WRITE_CALLBACK_ARG),
    )
}

/// The writing members: `write`, `_send`, `_writeRaw` and `end`; the rest belong to flushing.
pub(super) fn write_member(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
    member: Member,
) -> Outcome {
    match member {
        Member::Write => write_method(c, this, args),
        Member::Send => {
            let (data, encoding, callback) = write_arguments(c, args);
            let written = send(c, this, data, encoding, callback)?;
            Ok(c.boolean(written))
        }
        Member::WriteRaw => {
            let (data, encoding, callback) = write_arguments(c, args);
            let written = write_raw(c, this, data, encoding, callback)?;
            Ok(c.boolean(written))
        }
        Member::End => end(c, this, args),
        Member::Construct
        | Member::Errored
        | Member::Closed
        | Member::WritableFinished
        | Member::WritableObjectMode
        | Member::WritableLength
        | Member::WritableHighWaterMark
        | Member::WritableCorked
        | Member::Connection
        | Member::SetConnection
        | Member::RenderHeaders
        | Member::Cork
        | Member::Uncork
        | Member::SetTimeout
        | Member::Destroy
        | Member::StoreHeader
        | Member::SetHeader
        | Member::SetHeaders
        | Member::AppendHeader
        | Member::GetHeader
        | Member::GetHeaderNames
        | Member::GetRawHeaderNames
        | Member::GetHeaders
        | Member::HasHeader
        | Member::RemoveHeader
        | Member::ImplicitHeader
        | Member::HeadersSent
        | Member::WritableEnded
        | Member::WritableNeedDrain
        | Member::AddTrailers
        | Member::Finish
        | Member::Flush
        | Member::FlushOutput
        | Member::FlushHeaders
        | Member::Pipe
        | Member::OnFinish
        | Member::EmitError
        | Member::UncorkSocket
        | Member::SocketSetTimeout
        | Member::SocketDestroy => flush_member(c, this, args, member),
    }
}

/// `write(chunk, encoding, callback)`: a `false` result asks the caller to wait for `drain`.
fn write_method(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let (chunk, mut encoding, mut callback) = write_arguments(c, args);
    if c.is_callable_rooted(encoding)? {
        callback = encoding;
        encoding = c.null();
    }
    let written = write_chunk(c, this, chunk, encoding, callback, false)?;
    if !written {
        let yes = c.boolean(true);
        put_slot(c, this, Slot::NeedDrain, yes)?;
    }
    Ok(c.boolean(written))
}

/// The callback a write runs: the given function, or a no-op when it is not callable.
pub(super) fn callback_or_nop(
    c: &mut Context<'_>,
    callback: RootId,
) -> Result<RootId, RootedError> {
    if c.is_callable_rooted(callback)? {
        Ok(callback)
    } else {
        crate::modules::stream_shared_vm::intrinsic(c, |i| i.nop)
    }
}

fn is_simple_string_encoding(c: &mut Context<'_>, encoding: RootId) -> Result<bool, RootedError> {
    if !c.truthy_rooted(encoding)? {
        return Ok(true);
    }
    Ok(matches!(
        c.string_text(encoding)?.as_deref(),
        Some("utf8" | "latin1")
    ))
}

fn data_length(c: &mut Context<'_>, data: RootId) -> Result<f64, RootedError> {
    let length = get(c, data, "length")?;
    c.to_number(length)
}

pub(super) fn on_pending_data(
    c: &mut Context<'_>,
    this: RootId,
    length: f64,
) -> Result<(), RootedError> {
    let length = c.number(length);
    call_method(c, this, "_onPendingData", &[length]).map(drop)
}

/// `_send(data, encoding, callback, byteLength)`: the first send carries the head.
pub(crate) fn send(
    c: &mut Context<'_>,
    this: RootId,
    data: RootId,
    encoding: RootId,
    callback: RootId,
) -> Result<bool, RootedError> {
    let mut data = data;
    let header = get(c, this, "_header")?;
    if !truthy_member(c, this, "_headerSent")? && !is_null(c, header) && !is_undefined(c, header) {
        if is_string(c, data) && is_simple_string_encoding(c, encoding)? {
            let mut units = c.to_string_code_units(header)?;
            units.extend(c.to_string_code_units(data)?);
            data = c.string_units_rooted(&units);
        } else {
            let entry = c.object_rooted()?;
            put(c, entry, "data", header)?;
            let latin1 = c.string_rooted("latin1");
            put(c, entry, "encoding", latin1)?;
            let null = c.null();
            put(c, entry, "callback", null)?;
            let output = get(c, this, "outputData")?;
            call_method(c, output, "unshift", &[entry])?;
            let length = data_length(c, header)?;
            let size = number(c, this, "outputSize")?;
            put_number(c, this, "outputSize", size + length)?;
            on_pending_data(c, this, length)?;
        }
        put_bool(c, this, "_headerSent", true)?;
    }
    write_raw(c, this, data, encoding, callback)
}

/// `_writeRaw(data, encoding, callback)`: straight to the socket this message owns, or
/// into the output buffer.
fn write_raw(
    c: &mut Context<'_>,
    this: RootId,
    data: RootId,
    mut encoding: RootId,
    mut callback: RootId,
) -> Result<bool, RootedError> {
    let connection = socket(c, this)?;
    if !is_nullish(c, connection) && truthy_member(c, connection, "destroyed")? {
        return Ok(false);
    }
    if c.is_callable_rooted(encoding)? {
        callback = encoding;
        encoding = c.null();
    }
    if !is_nullish(c, connection) && owns_writable_socket(c, this, connection)? {
        return write_to_socket(c, this, connection, data, encoding, callback);
    }
    buffer_raw(c, this, data, encoding, callback)
}

/// Whether `connection` carries this message and can take writes.
fn owns_writable_socket(
    c: &mut Context<'_>,
    this: RootId,
    connection: RootId,
) -> Result<bool, RootedError> {
    let owner = get(c, connection, "_httpMessage")?;
    Ok(c.strict_equal_rooted(owner, this)? && truthy_member(c, connection, "writable")?)
}

/// Writes straight to the socket, flushing the output buffered before it came first.
fn write_to_socket(
    c: &mut Context<'_>,
    this: RootId,
    connection: RootId,
    data: RootId,
    encoding: RootId,
    callback: RootId,
) -> Result<bool, RootedError> {
    let output = get(c, this, "outputData")?;
    if number(c, output, "length")? > 0.0 {
        flush_output(c, this, connection)?;
    }
    let written = call_method(c, connection, "write", &[data, encoding, callback])?;
    c.truthy_rooted(written)
}

/// Buffers a raw write until the socket is assigned; reports whether the buffer is still
/// under its high-water mark.
fn buffer_raw(
    c: &mut Context<'_>,
    this: RootId,
    data: RootId,
    encoding: RootId,
    callback: RootId,
) -> Result<bool, RootedError> {
    let entry = c.object_rooted()?;
    put(c, entry, "data", data)?;
    put(c, entry, "encoding", encoding)?;
    put(c, entry, "callback", callback)?;
    let output = get(c, this, "outputData")?;
    call_method(c, output, "push", &[entry])?;
    let length = data_length(c, data)?;
    let size = number(c, this, "outputSize")? + length;
    put_number(c, this, "outputSize", size)?;
    on_pending_data(c, this, length)?;
    let mark = get_slot(c, this, Slot::HighWaterMark)?;
    let mark = c.to_number(mark)?;
    Ok(size < mark)
}

/// `onError(msg, err, callback)`: `callback(err)` then `error`, on the next tick.
pub(super) fn on_error(
    c: &mut Context<'_>,
    this: RootId,
    error: RootId,
    callback: RootId,
) -> Result<(), RootedError> {
    if truthy_member(c, this, "destroyed")? {
        return Ok(());
    }
    let emit_error = function(
        c,
        Member::EmitError,
        "emitErrorNt",
        &[this, error, callback],
    )?;
    next_tick(c, emit_error, &[])
}

pub(super) fn strict_content_length(
    c: &mut Context<'_>,
    this: RootId,
) -> Result<bool, RootedError> {
    let length = get(c, this, "_contentLength")?;
    Ok(truthy_member(c, this, "strictContentLength")?
        && c.rooted_value(length)
            .and_then(|value| value.as_number())
            .is_some()
        && !truthy_member(c, this, "_removedContLen")?
        && truthy_member(c, this, "_hasBody")?
        && !truthy_member(c, this, "chunkedEncoding")?)
}

pub(super) fn length_mismatch(c: &mut Context<'_>, written: f64, expected: f64) -> RootedError {
    throw_coded(
        c,
        ErrorClass::Error,
        crate::modules::codes::HTTP_CONTENT_LENGTH_MISMATCH,
        &format!(
            "Response body's content-length of {written} byte(s) does not match the content-length of {expected} byte(s) set in header"
        ),
    )
}

/// `write_(msg, chunk, encoding, callback, fromEnd)`.
pub(super) fn write_chunk(
    c: &mut Context<'_>,
    this: RootId,
    chunk: RootId,
    encoding: RootId,
    callback: RootId,
    from_end: bool,
) -> Result<bool, RootedError> {
    let callback = callback_or_nop(c, callback)?;
    check_chunk(c, chunk)?;
    if let Some(failure) = write_failure(c, this)? {
        fail_write(c, this, failure, callback)?;
        return Ok(false);
    }
    let length = byte_length(c, chunk, encoding)?;
    if truthy_member(c, this, "strictContentLength")? && strict_content_length(c, this)? {
        count_strict_bytes(c, this, length, from_end)?;
    }
    implicit_head(c, this, from_end, length)?;
    if !truthy_member(c, this, "_hasBody")? {
        return write_without_body(c, this, callback);
    }
    cork_for_chunk(c, this, from_end)?;
    send_chunk(c, this, chunk, encoding, callback, length)
}

/// A chunk is a string or a `Uint8Array`, and never `null`.
fn check_chunk(c: &mut Context<'_>, chunk: RootId) -> Result<(), RootedError> {
    if is_null(c, chunk) {
        return Err(errors::throw(c, StreamError::NullValues));
    }
    if !is_string(c, chunk) && !c.has_builtin_brand_rooted(chunk, BuiltinBrand::Uint8Array)? {
        return Err(
            match crate::modules::util_shared_vm::argument_type_error_with_expected(
                c,
                chunk,
                "chunk",
                "of type string or an instance of Buffer or Uint8Array",
            ) {
                Ok(error) | Err(error) => error,
            },
        );
    }
    Ok(())
}

/// Why a write must fail now: the message has ended, or its socket was destroyed.
fn write_failure(
    c: &mut Context<'_>,
    this: RootId,
) -> Result<Option<StreamError<'static>>, RootedError> {
    if truthy_member(c, this, "finished")? {
        Ok(Some(StreamError::WriteAfterEnd))
    } else if truthy_member(c, this, "destroyed")? {
        Ok(Some(StreamError::Destroyed("write")))
    } else {
        Ok(None)
    }
}

/// A failed write on a destroyed message queues its callback with the error; otherwise the
/// error goes through `onError`.
fn fail_write(
    c: &mut Context<'_>,
    this: RootId,
    failure: StreamError,
    callback: RootId,
) -> Result<(), RootedError> {
    let error = errors::create(c, failure)?;
    if truthy_member(c, this, "destroyed")? {
        next_tick(c, callback, &[error])?;
    } else {
        on_error(c, this, error, callback)?;
    }
    Ok(())
}

/// Counts `length` bytes against `Content-Length`: a body that overruns it fails, and at the
/// end a body that falls short does too.
fn count_strict_bytes(
    c: &mut Context<'_>,
    this: RootId,
    length: f64,
    from_end: bool,
) -> Result<(), RootedError> {
    let written = get_slot(c, this, Slot::BytesWritten)?;
    let written = c.to_number(written)?;
    let expected = number(c, this, "_contentLength")?;
    let total = written + length;
    if (from_end && total != expected) || (!from_end && total > expected) {
        return Err(length_mismatch(c, total, expected));
    }
    let total = c.number(total);
    put_slot(c, this, Slot::BytesWritten, total)
}

/// The first write renders the head unless one was rendered; a message ended with its body
/// sets the length its head will carry.
fn implicit_head(
    c: &mut Context<'_>,
    this: RootId,
    from_end: bool,
    length: f64,
) -> Result<(), RootedError> {
    if truthy_member(c, this, "_header")? {
        return Ok(());
    }
    if from_end {
        put_number(c, this, "_contentLength", length)?;
    }
    call_method(c, this, "_implicitHeader", &[]).map(drop)
}

/// A message without a body: a write is an error only where the caller asked for that,
/// otherwise its callback runs on the next tick.
fn write_without_body(
    c: &mut Context<'_>,
    this: RootId,
    callback: RootId,
) -> Result<bool, RootedError> {
    let reject = get_slot(c, this, Slot::RejectNonStandardBodyWrites)?;
    if c.truthy_rooted(reject)? {
        return Err(throw_coded(
            c,
            ErrorClass::Error,
            crate::modules::codes::HTTP_BODY_NOT_ALLOWED,
            "Adding content for this request method or response status is not allowed.",
        ));
    }
    next_tick(c, callback, &[])?;
    Ok(true)
}

/// A chunk written to a socket that is not yet corked is corked for the write, and uncorked
/// on the next tick.
fn cork_for_chunk(c: &mut Context<'_>, this: RootId, from_end: bool) -> Result<(), RootedError> {
    let connection = socket(c, this)?;
    if !from_end && !is_nullish(c, connection) && number(c, connection, "writableCorked")? == 0.0 {
        call_method(c, connection, "cork", &[])?;
        let uncork = function(c, Member::UncorkSocket, "connectionCorkNT", &[connection])?;
        next_tick(c, uncork, &[])?;
    }
    Ok(())
}

/// The frames of a chunked body: the size line, the chunk, and its CRLF; a body that is not
/// chunked goes out as it is.
fn send_chunk(
    c: &mut Context<'_>,
    this: RootId,
    chunk: RootId,
    encoding: RootId,
    callback: RootId,
    length: f64,
) -> Result<bool, RootedError> {
    let undefined = c.undefined();
    if truthy_member(c, this, "chunkedEncoding")? && data_length(c, chunk)? != 0.0 {
        let size = c.string_rooted(&format!(
            "{}{CRLF}",
            to_radix(length as u64, CHUNK_SIZE_RADIX)
        ));
        let latin1 = c.string_rooted("latin1");
        send(c, this, size, latin1, undefined)?;
        send(c, this, chunk, encoding, undefined)?;
        let crlf = c.string_rooted(CRLF);
        send(c, this, crlf, latin1, callback)
    } else {
        send(c, this, chunk, encoding, callback)
    }
}

fn to_radix(mut value: u64, radix: u32) -> String {
    if value == 0 {
        return "0".to_owned();
    }
    let mut digits = Vec::new();
    while value > 0 {
        digits.push(char::from_digit((value % u64::from(radix)) as u32, radix).unwrap_or('0'));
        value /= u64::from(radix);
    }
    digits.iter().rev().collect()
}
