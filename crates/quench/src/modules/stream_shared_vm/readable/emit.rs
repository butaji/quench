//! The `readable` event and the read-ahead: `onEofChunk`, `emitReadable`, and `maybeReadMore`.

use super::*;

/// `onEofChunk(stream, state)`.
pub(super) fn on_eof_chunk(
    c: &mut Context<'_>,
    stream: RootId,
    state: RootId,
) -> Result<(), RootedError> {
    let field = bits(c, state)?;
    if field & ENDED != 0 {
        return Ok(());
    }
    if field & DECODER != 0 {
        let decoder = get_slot(c, state, Slot::DecoderValue)?;
        let chunk = call_method(c, decoder, "end", &[])?;
        if c.truthy_rooted(chunk)? && length_of(c, chunk)? != 0.0 {
            let buffer = get(c, state, "buffer")?;
            call_method(c, buffer, "push", &[chunk])?;
            let size = state::chunk_size(c, state, chunk)?;
            let length = number(c, state, "length")?;
            put_number(c, state, "length", length + size)?;
        }
    }
    let field = change(c, state, ENDED, 0)?;
    if field & SYNC != 0 {
        emit_readable(c, stream)
    } else {
        change(c, state, EMITTED_READABLE, NEED_READABLE)?;
        emit_readable_now(c, stream)
    }
}

/// `emitReadable(stream)`: one `readable` event per tick.
pub(super) fn emit_readable(c: &mut Context<'_>, stream: RootId) -> Result<(), RootedError> {
    let state = state_of(c, stream)?;
    let field = change(c, state, 0, NEED_READABLE)?;
    if field & EMITTED_READABLE == 0 {
        change(c, state, EMITTED_READABLE, 0)?;
        tick(c, Tick::EmitReadable, &[stream])?;
    }
    Ok(())
}

pub(crate) fn emit_readable_tick(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let stream = arg(c, args, 0);
    emit_readable_now(c, stream)?;
    Ok(c.undefined())
}

/// `emitReadable_(stream)`.
fn emit_readable_now(c: &mut Context<'_>, stream: RootId) -> Result<(), RootedError> {
    let state = state_of(c, stream)?;
    let field = bits(c, state)?;
    if field & (state::DESTROYED | state::ERRORED) == 0
        && (number(c, state, "length")? != 0.0 || field & ENDED != 0)
    {
        emit(c, stream, "readable", &[])?;
        change(c, state, 0, EMITTED_READABLE)?;
    }
    let field = bits(c, state)?;
    if field & (FLOWING | ENDED) == 0
        && number(c, state, "length")? <= number(c, state, "highWaterMark")?
    {
        change(c, state, NEED_READABLE, 0)?;
    }
    flow(c, stream)
}

/// `maybeReadMore(stream, state)`: top the buffer up on the next tick.
pub(crate) fn maybe_read_more(
    c: &mut Context<'_>,
    stream: RootId,
    state: RootId,
) -> Result<(), RootedError> {
    if bits(c, state)? & (READING_MORE | READING | state::CONSTRUCTED) == state::CONSTRUCTED {
        change(c, state, READING_MORE, 0)?;
        tick(c, Tick::MaybeReadMore, &[stream, state])?;
    }
    Ok(())
}

pub(crate) fn maybe_read_more_tick(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let (stream, state) = (arg(c, args, 0), arg(c, args, 1));
    loop {
        let mark = c.root_scope_mark();
        let field = bits(c, state)?;
        let length = number(c, state, "length")?;
        let wanted =
            length < number(c, state, "highWaterMark")? || (field & FLOWING != 0 && length == 0.0);
        if field & (READING | ENDED) != 0 || !wanted {
            break;
        }
        read_count(c, stream, 0.0)?;
        let unchanged = number(c, state, "length")? == length;
        c.release_roots_since(mark, &[]);
        if unchanged {
            break;
        }
    }
    change(c, state, 0, READING_MORE)?;
    Ok(c.undefined())
}

pub(crate) fn default_read(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    Err(errors::throw(
        c,
        StreamError::MethodNotImplemented("_read()"),
    ))
}
