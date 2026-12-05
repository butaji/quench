//! Delivering a session's connection events, one per tick, and writing the frames its connection
//! queues, coalesced into one socket write per turn.

use super::events::dispatch;
use super::teardown::maybe_destroy;
use super::*;

/// The socket's data: the bytes read feed the connection, whose answers are sent at once.
pub(super) fn receive(
    c: &mut Context<'_>,
    session: RootId,
    chunk: RootId,
) -> Result<(), RootedError> {
    if destroyed(c, session)? {
        return Ok(());
    }
    let Some(bytes) = c.view_bytes_rooted(chunk) else {
        return Ok(());
    };
    update_timer(c, session)?;
    if with_connection(c, session, |connection| connection.receive(&bytes))?.is_none() {
        return Ok(());
    }
    // What the received frames call for is sent at once, as nghttp2 answers what it read.
    match handle_of(c, session)? {
        Some(key) => {
            drive(c, key)?;
            flush_writes(c, key)
        }
        None => Ok(()),
    }
}

pub(super) fn drive_object(c: &mut Context<'_>, session: RootId) -> Result<(), RootedError> {
    match handle_of(c, session)? {
        Some(key) => drive(c, key),
        None => Ok(()),
    }
}

/// Deliver the session's connection events, then schedule what it queued to be sent. A
/// delivery that submits more continues this loop rather than nesting its own.
pub(in super::super) fn drive(c: &mut Context<'_>, key: u64) -> Result<(), RootedError> {
    let started = with_state(c, |state| match state.sessions.get_mut(&key) {
        Some(handle) if !handle.driving => {
            handle.driving = true;
            true
        }
        _ => false,
    });
    if !started {
        return Ok(());
    }
    let result = deliver(c, key);
    with_state(c, |state| {
        if let Some(handle) = state.sessions.get_mut(&key) {
            handle.driving = false;
        }
    });
    result?;
    schedule_writes(c, key)
}

/// Deliver one event, then the rest on the next tick: Node calls into JavaScript once per
/// event, and the ticks one call queues run before the next event is delivered.
fn deliver(c: &mut Context<'_>, key: u64) -> Result<(), RootedError> {
    let step = with_state(c, |state| {
        let handle = state.sessions.get_mut(&key)?;
        let arrived = handle.connection.as_mut()?.take_events();
        handle.deferred.extend(arrived);
        if handle.continuation_scheduled {
            return None;
        }
        let event = handle.deferred.pop_front()?;
        Some((event, handle.object))
    });
    let Some((event, session)) = step else {
        return Ok(());
    };
    dispatch(c, session, event)?;
    let continuation = with_state(c, |state| {
        let handle = state.sessions.get_mut(&key)?;
        let more = !handle.deferred.is_empty()
            || handle
                .connection
                .as_ref()
                .is_some_and(Connection::has_events);
        (more && !std::mem::replace(&mut handle.continuation_scheduled, true))
            .then_some(handle.object)
    });
    if let Some(session) = continuation {
        let resume = closure(c, Member::ContinueDelivery, &[session])?;
        next_tick(c, resume, &[])?;
    }
    Ok(())
}

/// Send the connection's queued frames on the next immediate, coalescing what one turn
/// submits into one socket write, as Node's `MaybeScheduleWrite` does.
fn schedule_writes(c: &mut Context<'_>, key: u64) -> Result<(), RootedError> {
    let session = with_state(c, |state| {
        let handle = state.sessions.get_mut(&key)?;
        let wants = handle.connection.as_ref()?.wants_write();
        (wants && !std::mem::replace(&mut handle.write_scheduled, true)).then_some(handle.object)
    });
    let Some(session) = session else {
        return Ok(());
    };
    let flush = closure(c, Member::FlushWrites, &[session])?;
    set_immediate(c, flush, &[])
}

/// Frame and send what the connection queued, then deliver what framing completed. A closed
/// session whose frames are all sent finishes closing (`ongracefulclosecomplete`).
pub(super) fn flush_writes(c: &mut Context<'_>, key: u64) -> Result<(), RootedError> {
    let step = with_state(c, |state| {
        let handle = state.sessions.get_mut(&key)?;
        handle.write_scheduled = false;
        let output = handle.connection.as_mut()?.take_output();
        Some((output, handle.socket, handle.object))
    });
    let Some((output, socket, session)) = step else {
        return Ok(());
    };
    write_socket(c, socket, output)?;
    drive(c, key)?;
    if closed(c, session)? {
        let undefined = c.undefined();
        maybe_destroy(c, session, undefined)?;
    }
    Ok(())
}

/// `Member::FlushWrites`: the session's scheduled write, if it still has a connection.
pub(super) fn flush_session(c: &mut Context<'_>, session: RootId) -> Result<(), RootedError> {
    if let Some(key) = handle_of(c, session)? {
        flush_writes(c, key)?;
    }
    Ok(())
}

/// `Member::ContinueDelivery`: the tick delivering the session's next event.
pub(super) fn continue_delivery(c: &mut Context<'_>, session: RootId) -> Result<(), RootedError> {
    if let Some(key) = handle_of(c, session)? {
        with_state(c, |state| {
            if let Some(handle) = state.sessions.get_mut(&key) {
                handle.continuation_scheduled = false;
            }
        });
        drive(c, key)?;
    }
    Ok(())
}

/// Write a socket chunk, unless the socket is gone or cannot take it.
pub(super) fn write_socket(
    c: &mut Context<'_>,
    socket: RootId,
    output: Vec<u8>,
) -> Result<(), RootedError> {
    if output.is_empty()
        || truthy_member(c, socket, "destroyed")?
        || !truthy_member(c, socket, "writable")?
    {
        return Ok(());
    }
    let chunk = buffer(c, output)?;
    call_method(c, socket, "write", &[chunk]).map(drop)
}
