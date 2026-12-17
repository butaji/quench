//! File responses: `respondWithFD` and `respondWithFile`, their `fstat` checks, and the
//! descriptor's bytes sent after the head.

use super::respond::submit_head;
use super::state::{closed, destroyed, drive, stream_strict, update_timer, with_connection};
use super::*;
use crate::modules::node_errors_shared_vm::ensure_built;

/// The checks `respondWithFD` and `respondWithFile` share; the prepared headers.
fn file_response_head(
    c: &mut Context<'_>,
    stream: RootId,
    given: RootId,
    options: RootId,
) -> Result<(RootId, RootId), RootedError> {
    if destroyed(c, stream)? || closed(c, stream)? {
        return Err(throw(c, Fault::InvalidStream, &[]));
    }
    if has_flag(c, stream, stream_flags::HEADERS_SENT)? {
        return Err(throw(c, Fault::HeadersSent, &[]));
    }
    assert_is_object(c, options, "options", "Object")?;
    let options = spread(c, options)?;
    check_file_options(c, options)?;
    if truthy_member(c, options, "waitForTrailers")? {
        set_flag(c, stream, stream_flags::HAS_TRAILERS, true)?;
    }
    update_timer(c, stream)?;
    let (headers, status) = headers::response_object(c, given, options)?;
    if NO_PAYLOAD_STATUSES.contains(&status) || has_flag(c, stream, stream_flags::HEAD_REQUEST)? {
        return Err(throw(c, Fault::PayloadForbidden, &[&number_text(status)]));
    }
    Ok((headers, options))
}

/// `options.offset` and `options.length` are numbers when given, and `options.statCheck` is a
/// function when given.
fn check_file_options(c: &mut Context<'_>, options: RootId) -> Result<(), RootedError> {
    for (name, label) in [("offset", "options.offset"), ("length", "options.length")] {
        let value = get(c, options, name)?;
        if !is_undefined(c, value)
            && c.rooted_value(value)
                .and_then(|value| value.as_number())
                .is_none()
        {
            return Err(crate::modules::util_shared_vm::argument_value_error(
                c,
                value,
                label,
                "is invalid",
            )?);
        }
    }
    let stat_check = get(c, options, "statCheck")?;
    ensure_built(
        !(!is_undefined(c, stat_check) && !c.is_callable_rooted(stat_check)?),
        || {
            crate::modules::util_shared_vm::argument_value_error(
                c,
                stat_check,
                "options.statCheck",
                "is invalid",
            )
        },
    )?;
    Ok(())
}

fn fs_module(c: &mut Context<'_>) -> Outcome {
    crate::host::shared_vm::commonjs::fs_module(c)
}

/// `stream.respondWithFD(fd, headers, options)`.
pub(super) fn respond_with_fd(
    c: &mut Context<'_>,
    stream: RootId,
    fd: RootId,
    given: RootId,
    options: RootId,
) -> Result<(), RootedError> {
    let (headers, options) = file_response_head(c, stream, given, options)?;
    let fd = if c.is_object_rooted(fd)? {
        get(c, fd, "fd")?
    } else {
        fd
    };
    if c.rooted_value(fd)
        .and_then(|value| value.as_number())
        .is_none()
    {
        return Err(
            crate::modules::util_shared_vm::argument_type_error_with_expected(
                c,
                fd,
                "fd",
                &types_expectation("number,FileHandle"),
            )?,
        );
    }
    put_slot_bool(c, stream, Slot::OwnsFd, false)?;
    let stat_check = get(c, options, "statCheck")?;
    if !is_undefined(c, stat_check) {
        let fs = fs_module(c)?;
        let after = closure(c, Member::FileStat, &[stream, options, fd, headers])?;
        call_method(c, fs, "fstat", &[fd, after])?;
        return Ok(());
    }
    let offset = get(c, options, "offset")?;
    let length = get(c, options, "length")?;
    send_fd(c, stream, fd, headers, offset, length)
}

/// `stream.respondWithFile(path, headers, options)`.
pub(super) fn respond_with_file(
    c: &mut Context<'_>,
    stream: RootId,
    path: RootId,
    given: RootId,
    options: RootId,
) -> Result<(), RootedError> {
    let (headers, options) = file_response_head(c, stream, given, options)?;
    put_slot_bool(c, stream, Slot::OwnsFd, true)?;
    let fs = fs_module(c)?;
    let yes = c.boolean(true);
    let opened = closure(c, Member::FileOpened, &[stream, options, headers, yes])?;
    let mode = c.string_rooted("r");
    call_method(c, fs, "open", &[path, mode, opened]).map(drop)
}

/// A failure of a file response: `options.onError(error)`, else the stream's destruction.
fn file_failed(
    c: &mut Context<'_>,
    stream: RootId,
    options: RootId,
    error: RootId,
) -> Result<(), RootedError> {
    let on_error = get(c, options, "onError")?;
    if c.is_callable_rooted(on_error)? {
        let undefined = c.undefined();
        return c.call_rooted(on_error, undefined, &[error]).map(drop);
    }
    call_method(c, stream, "destroy", &[error]).map(drop)
}

fn close_fd(c: &mut Context<'_>, fd: RootId) -> Result<(), RootedError> {
    let fs = fs_module(c)?;
    // Like Node's `tryClose`, a failure to close is not the response's failure.
    let _closed =
        crate::modules::stream_shared_vm::attempt(call_method(c, fs, "closeSync", &[fd]))?;
    Ok(())
}

/// `afterOpen(session, options, headers, streamOptions, err, fd)`.
pub(super) fn file_opened(
    c: &mut Context<'_>,
    stream: RootId,
    options: RootId,
    headers: RootId,
    _owned: RootId,
    error: RootId,
    fd: RootId,
) -> Result<(), RootedError> {
    if c.truthy_rooted(error)? {
        return file_failed(c, stream, options, error);
    }
    if destroyed(c, stream)? || closed(c, stream)? {
        return close_fd(c, fd);
    }
    let fs = fs_module(c)?;
    let after = closure(c, Member::FileStat, &[stream, options, fd, headers])?;
    call_method(c, fs, "fstat", &[fd, after]).map(drop)
}

/// `doSendFD` and `doSendFileFD`: check the descriptor's stat, then respond with it.
pub(super) fn file_stat(
    c: &mut Context<'_>,
    stream: RootId,
    options: RootId,
    fd: RootId,
    headers: RootId,
    error: RootId,
    stat: RootId,
) -> Result<(), RootedError> {
    let owns = slot_truthy(c, stream, Slot::OwnsFd)?;
    if c.truthy_rooted(error)? {
        return stat_failed(c, stream, options, fd, owns, error);
    }
    let offset = get(c, options, "offset")?;
    let length = get(c, options, "length")?;
    let is_file = call_method(c, stat, "isFile", &[])?;
    let is_file = c.truthy_rooted(is_file)?;
    if let Some(fault) = fd_kind_fault(c, stat, owns && !is_file, offset, length)? {
        let failure = fault.error(c, &[])?;
        close_fd(c, fd)?;
        return file_failed(c, stream, options, failure);
    }
    if destroyed(c, stream)? || closed(c, stream)? {
        return abandon_stream(c, stream, fd, owns);
    }
    let offset_value = or_number(c, offset, 0.0);
    let stat_options = stat_range(c, offset_value, length)?;
    if stat_check_cancels(c, stream, options, stat, headers, stat_options, owns)?
        || has_flag(c, stream, stream_flags::HEADERS_SENT)?
    {
        if owns {
            close_fd(c, fd)?;
        }
        return Ok(());
    }
    let (start, span) = response_span(c, stat, headers, owns, is_file, stat_options, offset_value)?;
    send_fd(c, stream, fd, headers, start, span)
}

/// A file whose stat failed: an owned descriptor is closed and the response fails.
fn stat_failed(
    c: &mut Context<'_>,
    stream: RootId,
    options: RootId,
    fd: RootId,
    owns: bool,
    error: RootId,
) -> Result<(), RootedError> {
    if owns {
        close_fd(c, fd)?;
        return file_failed(c, stream, options, error);
    }
    call_method(c, stream, "destroy", &[error]).map(drop)
}

/// The fault for a descriptor that is a directory, or is a non-file sent with an offset or
/// length, when `check` asks for it.
fn fd_kind_fault(
    c: &mut Context<'_>,
    stat: RootId,
    check: bool,
    offset: RootId,
    length: RootId,
) -> Result<Option<Fault>, RootedError> {
    if !check {
        return Ok(None);
    }
    let directory = call_method(c, stat, "isDirectory", &[])?;
    let directory = c.truthy_rooted(directory)?;
    if is_undefined(c, offset) && is_undefined(c, length) && !directory {
        return Ok(None);
    }
    Ok(Some(if directory {
        Fault::SendFile
    } else {
        Fault::SendFileNoSeek
    }))
}

/// The stream was destroyed or closed before its file was stat'ed: an owned descriptor is
/// closed, and the stream is destroyed with `InvalidStream`.
fn abandon_stream(
    c: &mut Context<'_>,
    stream: RootId,
    fd: RootId,
    owns: bool,
) -> Result<(), RootedError> {
    if owns {
        close_fd(c, fd)?;
    }
    let failure = Fault::InvalidStream.error(c, &[])?;
    call_method(c, stream, "destroy", &[failure]).map(drop)
}

/// `value`, or the number `fallback` when it is `undefined`.
fn or_number(c: &mut Context<'_>, value: RootId, fallback: f64) -> RootId {
    if is_undefined(c, value) {
        c.number(fallback)
    } else {
        value
    }
}

/// The `{ offset, length }` range a file response reads, with `length` defaulting to all.
fn stat_range(c: &mut Context<'_>, offset: RootId, length: RootId) -> Result<RootId, RootedError> {
    let range = c.object_rooted()?;
    put(c, range, "offset", offset)?;
    let length = or_number(c, length, -1.0);
    put(c, range, "length", length)?;
    Ok(range)
}

/// Whether `options.statCheck(stat, headers[, range])` returned `false`, which cancels the
/// response.
fn stat_check_cancels(
    c: &mut Context<'_>,
    stream: RootId,
    options: RootId,
    stat: RootId,
    headers: RootId,
    stat_options: RootId,
    owns: bool,
) -> Result<bool, RootedError> {
    let stat_check = get(c, options, "statCheck")?;
    if !c.is_callable_rooted(stat_check)? {
        return Ok(false);
    }
    let args: Vec<RootId> = if owns {
        vec![stat, headers]
    } else {
        vec![stat, headers, stat_options]
    };
    let result = c.call_rooted(stat_check, stream, &args)?;
    Ok(c.rooted_value(result).and_then(|value| value.as_bool()) == Some(false))
}

/// The start and span of a file response: the stat range, narrowed to the file's size for a
/// regular file (which also sets `content-length` when the stream owns the descriptor).
fn response_span(
    c: &mut Context<'_>,
    stat: RootId,
    headers: RootId,
    owns: bool,
    is_file: bool,
    stat_options: RootId,
    offset_value: RootId,
) -> Result<(RootId, RootId), RootedError> {
    let start = get(c, stat_options, "offset")?;
    let mut span = get(c, stat_options, "length")?;
    if is_file {
        let size = crate::modules::stream_shared_vm::number(c, stat, "size")?;
        let from = c.to_number(start)?;
        let requested = c.to_number(span)?;
        let available = size - from;
        let length = if requested < 0.0 {
            available
        } else {
            available.min(requested)
        };
        span = c.number(length);
        if owns {
            put(c, headers, "content-length", span)?;
        }
    }
    let start = if owns { offset_value } else { start };
    Ok((start, span))
}

/// `processRespondWithFD(self, fd, headers, offset, length, streamOptions)`: respond, then
/// send the descriptor's bytes from `offset` for `length` (all when negative).
fn send_fd(
    c: &mut Context<'_>,
    stream: RootId,
    fd: RootId,
    headers: RootId,
    offset: RootId,
    length: RootId,
) -> Result<(), RootedError> {
    set_flag(c, stream, stream_flags::HEADERS_SENT, true)?;
    let strict = stream_strict(c, stream)?;
    let fields = match crate::modules::stream_shared_vm::attempt(headers::fields(
        c,
        headers,
        Pseudo::Response,
        strict,
    ))? {
        Ok(fields) => fields,
        Err(error) => return abort_file_head(c, stream, fd, error),
    };
    put_slot(c, stream, Slot::SentHeaders, headers)?;
    let null = c.null();
    put(c, stream, "_final", null)?;
    call_method(c, stream, "end", &[])?;
    let want_trailers = has_flag(c, stream, stream_flags::HAS_TRAILERS)?;
    submit_head(c, stream, &fields, false, want_trailers)?;
    let (start, limit) = read_range(c, offset, length)?;
    send_body(c, stream, fd, start, limit)?;
    if slot_truthy(c, stream, Slot::OwnsFd)? {
        close_fd(c, fd)?;
    }
    with_connection(c, stream, |connection, id| connection.shutdown(id))?;
    drive(c, stream)
}

/// A head that cannot be encoded: an owned descriptor is closed and the stream destroyed.
fn abort_file_head(
    c: &mut Context<'_>,
    stream: RootId,
    fd: RootId,
    error: RootId,
) -> Result<(), RootedError> {
    if slot_truthy(c, stream, Slot::OwnsFd)? {
        close_fd(c, fd)?;
    }
    call_method(c, stream, "destroy", &[error]).map(drop)
}

/// The `(start, limit)` bytes a descriptor response reads: from `offset` (zero by default),
/// `length` bytes long (all of them when negative or absent).
fn read_range(
    c: &mut Context<'_>,
    offset: RootId,
    length: RootId,
) -> Result<(f64, f64), RootedError> {
    let start = if is_undefined(c, offset) {
        0.0
    } else {
        c.to_number(offset)?.max(0.0)
    };
    let limit = if is_undefined(c, length) {
        -1.0
    } else {
        c.to_number(length)?
    };
    Ok((start, limit))
}

/// Write the descriptor's bytes from `start`, `limit` of them (all when negative), in chunks.
fn send_body(
    c: &mut Context<'_>,
    stream: RootId,
    fd: RootId,
    start: f64,
    limit: f64,
) -> Result<(), RootedError> {
    let fs = fs_module(c)?;
    let mut position = start;
    let mut remaining = if limit < 0.0 { f64::INFINITY } else { limit };
    while remaining > 0.0 {
        let size = (FILE_CHUNK as f64).min(remaining) as usize;
        let chunk = crate::modules::buffer_shared_vm::from_vec(c, vec![0; size])?;
        let zero = c.number(0.0);
        let size_value = c.number(size as f64);
        let position_value = c.number(position);
        let read = call_method(
            c,
            fs,
            "readSync",
            &[fd, chunk, zero, size_value, position_value],
        )?;
        let read = c.to_number(read)? as usize;
        if read == 0 {
            break;
        }
        let mut bytes = c.view_bytes_rooted(chunk).unwrap_or_default();
        bytes.truncate(read);
        with_connection(c, stream, |connection, id| connection.write(id, bytes))?;
        position += read as f64;
        remaining -= read as f64;
    }
    Ok(())
}
