//! `readableAddChunk`: the `push` and `unshift` paths in byte mode and object mode, and the
//! buffering of an accepted chunk.

use super::*;

pub(crate) fn push(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    add(c, this, args, false)
}

pub(crate) fn unshift(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    add(c, this, args, true)
}

fn add(c: &mut Context<'_>, stream: RootId, args: &[RootId], front: bool) -> Outcome {
    let (chunk, encoding) = (arg(c, args, 0), arg(c, args, 1));
    let state = state_of(c, stream)?;
    let more = if state::has(c, state, state::OBJECT_MODE)? {
        add_object(c, stream, state, chunk, encoding, front)?
    } else {
        add_bytes(c, stream, state, chunk, encoding, front)?
    };
    Ok(c.boolean(more))
}

fn end_chunk(c: &mut Context<'_>, stream: RootId, state: RootId) -> Result<bool, RootedError> {
    change(c, state, 0, READING)?;
    on_eof_chunk(c, stream, state)?;
    Ok(false)
}

fn invalid_chunk(c: &mut Context<'_>, stream: RootId, chunk: RootId) -> Result<(), RootedError> {
    let error = errors::invalid_argument_type(c, chunk, "chunk", errors::CHUNK_TYPES)?;
    error_or_destroy(c, stream, error, false)?;
    Ok(())
}

/// The state's field once a push is accepted (`READING` set), or `None` when the push is
/// refused: after the end (reported), or once destroyed or errored.
fn begin_push(
    c: &mut Context<'_>,
    stream: RootId,
    state: RootId,
) -> Result<Option<u32>, RootedError> {
    let field = bits(c, state)?;
    if field & ENDED != 0 {
        let error = errors::create(c, StreamError::PushAfterEof)?;
        error_or_destroy(c, stream, error, false)?;
        return Ok(None);
    }
    if field & (state::DESTROYED | state::ERRORED) != 0 {
        return Ok(None);
    }
    change(c, state, 0, READING).map(Some)
}

/// The chunk and encoding a byte-mode push stores, or `None` once an invalid chunk is reported.
fn byte_chunk(
    c: &mut Context<'_>,
    stream: RootId,
    state: RootId,
    chunk: RootId,
    encoding: RootId,
    front: bool,
) -> Result<Option<(RootId, RootId)>, RootedError> {
    let (mut chunk, mut encoding) = (chunk, encoding);
    if is_string(c, chunk) {
        encoding = default_encoding(c, encoding, state)?;
        let current = get(c, state, "encoding")?;
        if !c.strict_equal_rooted(current, encoding)? {
            if front && c.truthy_rooted(current)? {
                chunk = reencode(c, chunk, encoding, current)?;
            } else {
                chunk = encode(c, chunk, encoding)?;
                encoding = c.string_rooted("");
            }
        }
    } else if !front && is_buffer(c, chunk)? {
        encoding = c.string_rooted("");
    } else if is_view(c, chunk)? {
        chunk = view_to_buffer(c, chunk)?;
        encoding = c.string_rooted("");
    } else if !is_undefined(c, chunk) && !is_buffer(c, chunk)? {
        invalid_chunk(c, stream, chunk)?;
        return Ok(None);
    }
    Ok(Some((chunk, encoding)))
}

/// Whether a chunk holds nothing to buffer: falsy, or of zero length.
fn is_empty_chunk(c: &mut Context<'_>, chunk: RootId) -> Result<bool, RootedError> {
    Ok(!c.truthy_rooted(chunk)? || length_of(c, chunk)? <= 0.0)
}

/// A zero-length push: nothing is buffered, and a non-front one re-arms the read.
fn empty_push(
    c: &mut Context<'_>,
    stream: RootId,
    state: RootId,
    front: bool,
) -> Result<bool, RootedError> {
    if !front {
        change(c, state, 0, READING)?;
        maybe_read_more(c, stream, state)?;
    }
    can_push_more(c, state)
}

/// The decoder's `write(chunk)`: the text a pending decoder yields for `chunk`.
fn decode_pending(c: &mut Context<'_>, state: RootId, chunk: RootId) -> Outcome {
    let decoder = get_slot(c, state, Slot::DecoderValue)?;
    call_method(c, decoder, "write", &[chunk])
}

/// The byte-mode `push`/`unshift` (`readableAddChunk{Push,Unshift}ByteMode`).
fn add_bytes(
    c: &mut Context<'_>,
    stream: RootId,
    state: RootId,
    chunk: RootId,
    encoding: RootId,
    front: bool,
) -> Result<bool, RootedError> {
    if is_null(c, chunk) {
        return end_chunk(c, stream, state);
    }
    let Some((mut chunk, encoding)) = byte_chunk(c, stream, state, chunk, encoding, front)? else {
        return Ok(false);
    };
    if is_empty_chunk(c, chunk)? {
        return empty_push(c, stream, state, front);
    }
    if front {
        return add_front(c, stream, state, chunk);
    }
    let Some(field) = begin_push(c, stream, state)? else {
        return Ok(false);
    };
    if field & DECODER != 0 && !c.truthy_rooted(encoding)? {
        chunk = decode_pending(c, state, chunk)?;
        if length_of(c, chunk)? == 0.0 {
            maybe_read_more(c, stream, state)?;
            return can_push_more(c, state);
        }
    }
    add_chunk(c, stream, state, chunk, false)?;
    can_push_more(c, state)
}

/// The object-mode `push`/`unshift`.
fn add_object(
    c: &mut Context<'_>,
    stream: RootId,
    state: RootId,
    chunk: RootId,
    encoding: RootId,
    front: bool,
) -> Result<bool, RootedError> {
    if is_null(c, chunk) {
        return end_chunk(c, stream, state);
    }
    if front {
        return add_front(c, stream, state, chunk);
    }
    let Some(field) = begin_push(c, stream, state)? else {
        return Ok(false);
    };
    let chunk = if field & DECODER != 0 && !c.truthy_rooted(encoding)? {
        decode_pending(c, state, chunk)?
    } else {
        chunk
    };
    add_chunk(c, stream, state, chunk, false)?;
    can_push_more(c, state)
}

/// `readableAddChunkUnshiftValue`.
fn add_front(
    c: &mut Context<'_>,
    stream: RootId,
    state: RootId,
    chunk: RootId,
) -> Result<bool, RootedError> {
    let field = bits(c, state)?;
    if field & END_EMITTED != 0 {
        let error = errors::create(c, StreamError::UnshiftAfterEndEvent)?;
        error_or_destroy(c, stream, error, false)?;
    } else if field & (state::DESTROYED | state::ERRORED) != 0 {
        return Ok(false);
    } else {
        add_chunk(c, stream, state, chunk, true)?;
    }
    can_push_more(c, state)
}

fn can_push_more(c: &mut Context<'_>, state: RootId) -> Result<bool, RootedError> {
    if state::has(c, state, ENDED)? {
        return Ok(false);
    }
    let length = number(c, state, "length")?;
    let mark = number(c, state, "highWaterMark")?;
    Ok(length < mark || length == 0.0)
}

/// `state.awaitDrainWriters` emptied: the set cleared, or the single writer forgotten.
pub(super) fn clear_await_drain(c: &mut Context<'_>, state: RootId) -> Result<(), RootedError> {
    if state::has(c, state, MULTI_AWAIT_DRAIN)? {
        let writers = get(c, state, "awaitDrainWriters")?;
        call_method(c, writers, "clear", &[])?;
    } else {
        let null = c.null();
        put(c, state, "awaitDrainWriters", null)?;
    }
    Ok(())
}

/// `addChunk(stream, state, chunk, addToFront)`.
fn add_chunk(
    c: &mut Context<'_>,
    stream: RootId,
    state: RootId,
    chunk: RootId,
    front: bool,
) -> Result<(), RootedError> {
    let field = bits(c, state)?;
    let direct = field & (FLOWING | SYNC | DATA_LISTENING) == FLOWING | DATA_LISTENING
        && number(c, state, "length")? == 0.0;
    if direct {
        clear_await_drain(c, state)?;
        change(c, state, DATA_EMITTED, 0)?;
        emit(c, stream, "data", &[chunk])?;
    } else {
        let size = state::chunk_size(c, state, chunk)?;
        let length = number(c, state, "length")?;
        put_number(c, state, "length", length + size)?;
        let buffer = get(c, state, "buffer")?;
        if front {
            let index = number(c, state, "bufferIndex")?;
            if index > 0.0 {
                put_number(c, state, "bufferIndex", index - 1.0)?;
                put(c, buffer, &((index - 1.0) as u64).to_string(), chunk)?;
            } else {
                call_method(c, buffer, "unshift", &[chunk])?;
            }
        } else {
            call_method(c, buffer, "push", &[chunk])?;
        }
        if state::has(c, state, NEED_READABLE)? {
            emit_readable(c, stream)?;
        }
    }
    maybe_read_more(c, stream, state)
}
