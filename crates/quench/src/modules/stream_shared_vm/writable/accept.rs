//! The chunk side of `Writable.prototype.write`: the encoding and type normalization a chunk gets
//! before it is buffered or written, and the refusal of writes to an ending or destroyed stream.

use super::buffer::write_or_buffer;
use super::*;

/// What `_write` returns: whether more may be written, or the error the write failed with.
pub(super) enum Written {
    More(bool),
    Failed(RootId),
}

/// The encoding a write is recorded under: the caller's, when it names a known encoding, or the
/// stream's default (`utf8` when the stream defaults to it).
fn settle_encoding(
    c: &mut Context<'_>,
    state: RootId,
    encoding: RootId,
    field: u32,
) -> Result<RootId, RootedError> {
    if !c.truthy_rooted(encoding)? {
        return if field & DEFAULT_UTF8_ENCODING != 0 {
            Ok(c.string_rooted("utf8"))
        } else {
            get(c, state, "defaultEncoding")
        };
    }
    let name = c.string_text(encoding)?;
    if name
        .as_deref()
        .is_some_and(|name| name == "buffer" || state::is_encoding(name))
    {
        return Ok(encoding);
    }
    let shown = c.to_string(encoding)?;
    Err(errors::throw(c, StreamError::UnknownEncoding(shown)))
}

/// Node's `write` normalization for a stream that is not in object mode: the chunk's encoding
/// and, for a string under `decodeStrings`, the chunk itself as a buffer.
fn normalize_chunk(
    c: &mut Context<'_>,
    state: RootId,
    chunk: RootId,
    encoding: RootId,
) -> Result<(RootId, RootId), RootedError> {
    let field = bits(c, state)?;
    if field & state::OBJECT_MODE != 0 {
        return Ok((chunk, encoding));
    }
    let encoding = settle_encoding(c, state, encoding, field)?;
    if is_string(c, chunk) {
        if field & DECODE_STRINGS == 0 {
            return Ok((chunk, encoding));
        }
        let buffer = encode(c, chunk, encoding)?;
        return Ok((buffer, c.string_rooted("buffer")));
    }
    if is_buffer(c, chunk)? {
        return Ok((chunk, c.string_rooted("buffer")));
    }
    if is_view(c, chunk)? {
        let buffer = view_to_buffer(c, chunk)?;
        return Ok((buffer, c.string_rooted("buffer")));
    }
    let error = errors::invalid_argument_type(c, chunk, "chunk", errors::CHUNK_TYPES)?;
    Err(c.throw(error))
}

/// The failure a write to a stream that is ending or destroyed is refused with.
fn refusal(
    c: &mut Context<'_>,
    state: RootId,
) -> Result<Option<StreamError<'static>>, RootedError> {
    let field = bits(c, state)?;
    Ok(if field & ENDING != 0 {
        Some(StreamError::WriteAfterEnd)
    } else if field & state::DESTROYED != 0 {
        Some(StreamError::Destroyed("write"))
    } else {
        None
    })
}

/// `_write(stream, chunk, encoding, cb)`.
pub(super) fn write_chunk(
    c: &mut Context<'_>,
    stream: RootId,
    chunk: RootId,
    encoding: RootId,
    callback: RootId,
) -> Result<Written, RootedError> {
    let state = state_of(c, stream)?;
    let callback = if c.is_callable_rooted(callback)? {
        callback
    } else {
        intrinsic(c, |i| i.nop)?
    };
    if is_null(c, chunk) {
        return Err(errors::throw(c, StreamError::NullValues));
    }
    let (chunk, encoding) = normalize_chunk(c, state, chunk, encoding)?;
    if let Some(failure) = refusal(c, state)? {
        let error = errors::create(c, failure)?;
        next_tick(c, callback, &[error])?;
        error_or_destroy(c, stream, error, true)?;
        return Ok(Written::Failed(error));
    }
    let pending = number(c, state, "pendingcb")?;
    put_number(c, state, "pendingcb", pending + 1.0)?;
    write_or_buffer(c, stream, state, chunk, encoding, callback).map(Written::More)
}
