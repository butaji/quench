//! `end()`: the message's last chunk, its trailers, and the final frame that carries the
//! head or the body's end, then the socket released to finish the message.

use super::write::{
    callback_or_nop, length_mismatch, on_error, send, strict_content_length, write_arguments,
    write_chunk,
};
use super::*;
use crate::modules::keys::CRLF;
use crate::modules::stream_shared_vm::errors::{self, StreamError};

/// `end(chunk, encoding, callback)`: a function in the chunk or encoding slot is the callback.
pub(super) fn end(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let (chunk, encoding, callback) = end_arguments(c, args)?;
    let connection = socket(c, this)?;
    let has_chunk = c.truthy_rooted(chunk)?;
    if truthy_member(c, this, "finished")? {
        if has_chunk {
            reject_write_after_end(c, this, callback)?;
        } else {
            report_already_finished(c, this, callback)?;
        }
        return Ok(this);
    }
    if has_chunk {
        if !is_nullish(c, connection) {
            call_method(c, connection, "cork", &[])?;
        }
        let null = c.null();
        write_chunk(c, this, chunk, encoding, null, true)?;
    } else if !truthy_member(c, this, "_header")? {
        if !is_nullish(c, connection) {
            call_method(c, connection, "cork", &[])?;
        }
        put_number(c, this, "_contentLength", 0.0)?;
        call_method(c, this, "_implicitHeader", &[])?;
    }
    if c.is_callable_rooted(callback)? {
        once(c, this, "finish", callback)?;
    }
    check_strict_end(c, this)?;
    send_last_frame(c, this, has_chunk)?;
    release_socket(c, this)?;
    Ok(this)
}

/// The `(chunk, encoding, callback)` of an `end` call, with an omitted argument `null` and a
/// function in the chunk or encoding slot taken as the callback.
fn end_arguments(
    c: &mut Context<'_>,
    args: &[RootId],
) -> Result<(RootId, RootId, RootId), RootedError> {
    let (mut chunk, mut encoding, mut callback) = write_arguments(c, args);
    if c.is_callable_rooted(chunk)? {
        callback = chunk;
        chunk = c.null();
        encoding = c.null();
    } else if c.is_callable_rooted(encoding)? {
        callback = encoding;
        encoding = c.null();
    }
    Ok((chunk, encoding, callback))
}

/// A chunk passed to `end` after the message ended fails through `onError`.
fn reject_write_after_end(
    c: &mut Context<'_>,
    this: RootId,
    callback: RootId,
) -> Result<(), RootedError> {
    let error = errors::create(c, StreamError::WriteAfterEnd)?;
    let callback = callback_or_nop(c, callback)?;
    on_error(c, this, error, callback)
}

/// `end` on a message that already finished: the callback waits for `finish`, or fails with
/// `AlreadyFinished`.
fn report_already_finished(
    c: &mut Context<'_>,
    this: RootId,
    callback: RootId,
) -> Result<(), RootedError> {
    if !c.is_callable_rooted(callback)? {
        return Ok(());
    }
    let finished = get(c, this, "writableFinished")?;
    if !c.truthy_rooted(finished)? {
        crate::modules::stream_shared_vm::on(c, this, "finish", callback)?;
    } else {
        let error = errors::create(c, StreamError::AlreadyFinished("end"))?;
        let undefined = c.undefined();
        c.call_rooted(callback, undefined, &[error])?;
    }
    Ok(())
}

/// A body with a `Content-Length` must have written exactly that many bytes by the end.
fn check_strict_end(c: &mut Context<'_>, this: RootId) -> Result<(), RootedError> {
    if !strict_content_length(c, this)? {
        return Ok(());
    }
    let written = get_slot(c, this, Slot::BytesWritten)?;
    let written = c.to_number(written)?;
    let expected = number(c, this, "_contentLength")?;
    if written != expected {
        return Err(length_mismatch(c, written, expected));
    }
    Ok(())
}

/// The message's final frame: the terminating chunk and trailers, an empty write that carries
/// the head, or only `finish` on the next tick. `finish` runs once that frame is written.
fn send_last_frame(c: &mut Context<'_>, this: RootId, has_chunk: bool) -> Result<(), RootedError> {
    let finish = function(c, Member::OnFinish, "", &[this])?;
    let latin1 = c.string_rooted("latin1");
    if truthy_member(c, this, "_hasBody")? && truthy_member(c, this, "chunkedEncoding")? {
        let trailer = get(c, this, "_trailer")?;
        let trailer = c.to_string(trailer)?;
        let last = c.string_rooted(&format!("0{CRLF}{trailer}{CRLF}"));
        send(c, this, last, latin1, finish)?;
    } else if !truthy_member(c, this, "_headerSent")?
        || number(c, this, "writableLength")? > 0.0
        || has_chunk
    {
        let empty = c.string_rooted("");
        send(c, this, empty, latin1, finish)?;
    } else {
        next_tick(c, finish, &[])?;
    }
    Ok(())
}

/// Uncorks the socket this message owns, marks the message finished, and, when nothing is
/// left buffered, finishes it on the socket.
fn release_socket(c: &mut Context<'_>, this: RootId) -> Result<(), RootedError> {
    let connection = socket(c, this)?;
    if !is_nullish(c, connection) {
        while number(c, connection, "writableCorked")? > 0.0 {
            call_method(c, connection, "uncork", &[])?;
        }
    }
    let zero = c.number(0.0);
    put_slot(c, this, Slot::Corked, zero)?;
    put_bool(c, this, "finished", true)?;
    let output = get(c, this, "outputData")?;
    if number(c, output, "length")? == 0.0 && !is_nullish(c, connection) {
        let owner = get(c, connection, "_httpMessage")?;
        if c.strict_equal_rooted(owner, this)? {
            call_method(c, this, "_finish", &[])?;
        }
    }
    Ok(())
}
