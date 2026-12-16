//! Trailers: the `wantTrailers` handshake and `sendTrailers`.

use super::close::maybe_destroy;
use super::state::{closed, destroyed, drive, stream_strict, update_timer, with_connection};
use super::*;
use crate::modules::node_errors_shared_vm::ensure;

/// `onStreamTrailers()`.
pub(in super::super) fn on_trailers(
    c: &mut Context<'_>,
    stream: RootId,
) -> Result<(), RootedError> {
    put_slot_bool(c, stream, Slot::TrailersReady, true)?;
    if destroyed(c, stream)? || closed(c, stream)? {
        return Ok(());
    }
    if !emit(c, stream, "wantTrailers", &[])? {
        let empty = c.object_rooted()?;
        call_method(c, stream, "sendTrailers", &[empty])?;
    }
    Ok(())
}

/// `stream.sendTrailers(headers)`.
pub(super) fn send_trailers(
    c: &mut Context<'_>,
    stream: RootId,
    given: RootId,
) -> Result<(), RootedError> {
    if destroyed(c, stream)? || closed(c, stream)? {
        return Err(throw(c, Fault::InvalidStream, &[]));
    }
    let sent = get_slot(c, stream, Slot::SentTrailers)?;
    if c.truthy_rooted(sent)? {
        return Err(throw(c, Fault::TrailersAlreadySent, &[]));
    }
    ensure(!slot_truthy(c, stream, Slot::TrailersReady)?, || {
        throw(c, Fault::TrailersNotReady, &[])
    })?;
    assert_is_object(c, given, "headers", "Object")?;
    let headers = headers::null_copy(c, given)?;
    update_timer(c, stream)?;
    let strict = stream_strict(c, stream)?;
    headers::fields(c, headers, Pseudo::Trailer, strict)?;
    put_slot(c, stream, Slot::SentTrailers, headers)?;
    let finish = closure(c, Member::FinishSendTrailers, &[stream, headers])?;
    set_immediate(c, finish, &[])
}

/// `finishSendTrailers(stream, headersList)`.
pub(super) fn finish_send_trailers(
    c: &mut Context<'_>,
    stream: RootId,
    headers: RootId,
) -> Result<(), RootedError> {
    if destroyed(c, stream)? {
        return Ok(());
    }
    set_flag(c, stream, stream_flags::HAS_TRAILERS, false)?;
    let strict = stream_strict(c, stream)?;
    let fields = headers::fields(c, headers, Pseudo::Trailer, strict)?;
    with_connection(c, stream, |connection, id| {
        connection.submit_trailers(id, &fields)
    })?;
    drive(c, stream)?;
    maybe_destroy(c, stream, ErrorCode::NoError as u32)
}
