//! Writes and the writable side: queued DATA, completion once framed, and `_final`.

use super::state::{destroyed, drive, live, pending, update_timer, with_connection};
use super::*;

/// The octets of a written chunk: a byte view, or a string in its encoding.
fn chunk_bytes(
    c: &mut Context<'_>,
    chunk: RootId,
    encoding: RootId,
) -> Result<Vec<u8>, RootedError> {
    if let Some(bytes) = c.view_bytes_rooted(chunk) {
        return Ok(bytes);
    }
    let encoding =
        if is_undefined(c, encoding) || c.string_text(encoding)?.as_deref() == Some("buffer") {
            None
        } else {
            Some(encoding)
        };
    crate::modules::buffer_shared_vm::encode_bytes(c, chunk, encoding)
}

/// The `(chunk, encoding)` pairs of a list of `{ chunk, encoding }` entries.
pub(super) fn chunk_pairs(
    c: &mut Context<'_>,
    entries: RootId,
) -> Result<Vec<(RootId, RootId)>, RootedError> {
    let mut pairs = Vec::new();
    for entry in c.array_like_values_rooted(entries)? {
        let chunk = get(c, entry, "chunk")?;
        let encoding = get(c, entry, "encoding")?;
        pairs.push((chunk, encoding));
    }
    Ok(pairs)
}

/// `kWriteGeneric(writev, data, encoding, cb)`: queue the chunks, completing `callback`
/// once all are framed.
pub(super) fn write(
    c: &mut Context<'_>,
    stream: RootId,
    chunks: &[(RootId, RootId)],
    callback: RootId,
) -> Result<(), RootedError> {
    if pending(c, stream)? {
        return defer_write(c, stream, chunks, callback);
    }
    if destroyed(c, stream)? {
        return Ok(());
    }
    update_timer(c, stream)?;
    if !has_flag(c, stream, stream_flags::HEADERS_SENT)? {
        call_method(c, stream, "respond", &[])?;
    }
    let mut payloads = Vec::with_capacity(chunks.len());
    for &(chunk, encoding) in chunks {
        payloads.push(chunk_bytes(c, chunk, encoding)?);
    }
    frame_write(c, stream, payloads, callback)
}

/// Queue the chunks of a write until the stream has its id, then write them.
fn defer_write(
    c: &mut Context<'_>,
    stream: RootId,
    chunks: &[(RootId, RootId)],
    callback: RootId,
) -> Result<(), RootedError> {
    let mut entries = Vec::with_capacity(chunks.len());
    for &(chunk, encoding) in chunks {
        let entry = c.object_rooted()?;
        put(c, entry, "chunk", chunk)?;
        put(c, entry, "encoding", encoding)?;
        entries.push(entry);
    }
    let entries = c.array_rooted(&entries)?;
    let retry = closure(c, Member::WriteWhenReady, &[stream, entries, callback])?;
    once(c, stream, "ready", retry)
}

/// Record a write of `payloads` completing `callback`, then frame its chunks.
fn frame_write(
    c: &mut Context<'_>,
    stream: RootId,
    payloads: Vec<Vec<u8>>,
    callback: RootId,
) -> Result<(), RootedError> {
    let Some(key) = handle_of(c, stream)? else {
        return Ok(());
    };
    let retained = c.retain(callback)?;
    let count = payloads.len();
    with_state(c, |state| {
        if let Some(handle) = state.streams.get_mut(&key) {
            handle.writes.push_back((retained, count));
        }
    });
    if count == 0 {
        return write_done_count(c, stream, 0);
    }
    for payload in payloads {
        with_connection(c, stream, |connection, id| connection.write(id, payload))?;
    }
    drive(c, stream)
}

/// A chunk of the stream was framed: complete the write it belongs to once all its chunks are.
pub(in super::super) fn write_done(c: &mut Context<'_>, stream: RootId) -> Result<(), RootedError> {
    write_done_count(c, stream, 1)
}

fn write_done_count(c: &mut Context<'_>, stream: RootId, framed: usize) -> Result<(), RootedError> {
    let Some(key) = handle_of(c, stream)? else {
        return Ok(());
    };
    let completed = with_state(c, |state| {
        let handle = state.streams.get_mut(&key)?;
        let front = handle.writes.front_mut()?;
        front.1 = front.1.saturating_sub(framed);
        if front.1 == 0 {
            handle.writes.pop_front().map(|(callback, _)| callback)
        } else {
            None
        }
    });
    let Some(callback) = completed else {
        return Ok(());
    };
    let callback = session::release_to_local(c, callback);
    let undefined = c.undefined();
    c.call_rooted(callback, undefined, &[]).map(drop)
}

/// `_final(cb)`.
pub(super) fn finalize(
    c: &mut Context<'_>,
    stream: RootId,
    callback: RootId,
) -> Result<(), RootedError> {
    if pending(c, stream)? {
        let retry = closure(c, Member::FinalWhenReady, &[stream, callback])?;
        return once(c, stream, "ready", retry);
    }
    shutdown_writable(c, stream, callback)
}

/// `shutdownWritable(callback)`.
fn shutdown_writable(
    c: &mut Context<'_>,
    stream: RootId,
    callback: RootId,
) -> Result<(), RootedError> {
    let undefined = c.undefined();
    if live(c, stream)?.is_none() || slot_truthy(c, stream, Slot::ShutdownWritableCalled)? {
        return c.call_rooted(callback, undefined, &[]).map(drop);
    }
    put_slot_bool(c, stream, Slot::ShutdownWritableCalled, true)?;
    with_connection(c, stream, |connection, id| connection.shutdown(id))?;
    let maybe_destroy = class(c, Class::StreamMaybeDestroy)?;
    on(c, stream, "finish", maybe_destroy)?;
    c.call_rooted(callback, undefined, &[])?;
    drive(c, stream)
}
