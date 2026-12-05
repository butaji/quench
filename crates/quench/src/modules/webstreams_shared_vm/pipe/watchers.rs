//! `pipe`'s watchers: the abort signal the pipe follows, the source and destination reactions
//! that shut it down, and the close of a destination that is already closing.

use super::*;
use crate::modules::host_members::function;

/// Follows `signal` when there is one: returns whether the pipe is still open, which an already
/// aborted signal ends at once.
pub(super) fn subscribe_signal(
    c: &mut Context<'_>,
    pipe: RootId,
    signal: RootId,
) -> Result<bool, RootedError> {
    if is_undefined(c, signal) {
        return Ok(true);
    }
    if crate::modules::abort_controller_shared_vm::aborted(c, signal)? {
        abort_algorithm(c, pipe)?;
        return Ok(false);
    }
    let listener = function(c, Member::Abort, "", &[pipe])?;
    let options = literal(c, &[], &[])?;
    let once = c.boolean(true);
    put(c, options, "once", once)?;
    let kind = c.string_rooted("abort");
    let add = get(c, signal, "addEventListener")?;
    c.call_rooted(add, signal, &[kind, listener, options])?;
    put(c, pipe, LISTENER, listener)?;
    Ok(true)
}

/// The source's and destination's errored and closed reactions.
pub(super) fn watch_ends(
    c: &mut Context<'_>,
    source: RootId,
    dest: RootId,
    reader: RootId,
    writer: RootId,
    pipe: RootId,
) -> Done {
    let reader_closed = get(c, reader, CLOSED)?;
    let source_errored = readable::state(c, source)? == readable::State::Errored;
    watch_errored(
        c,
        source,
        reader_closed,
        Member::SourceErrored,
        pipe,
        source_errored,
    )?;
    let writer_closed = get(c, writer, CLOSED)?;
    let dest_errored = writable::state(c, dest)? == writable::State::Errored;
    watch_errored(
        c,
        dest,
        writer_closed,
        Member::DestErrored,
        pipe,
        dest_errored,
    )?;
    watch_source_closure(c, source, reader_closed, pipe)
}

/// The source's reader closing shuts the pipe's source side at once when the source is already
/// closed, and otherwise when it closes.
fn watch_source_closure(
    c: &mut Context<'_>,
    source: RootId,
    reader_closed: RootId,
    pipe: RootId,
) -> Done {
    if readable::state(c, source)? == readable::State::Closed {
        source_closed(c, pipe)
    } else {
        upon(
            c,
            reader_closed,
            Some(Member::SourceClosed),
            Some(Member::Nop),
            &[pipe],
        )
        .map(drop)
    }
}

/// A destination that is closing or closed shuts the pipe down, cancelling the source unless
/// `preventCancel` prevents it.
pub(super) fn shutdown_if_dest_closed(c: &mut Context<'_>, dest: RootId, pipe: RootId) -> Done {
    let closing = writable::close_queued_or_in_flight(c, dest)?
        || writable::state(c, dest)? == writable::State::Closed;
    if !closing {
        return Ok(());
    }
    let error = create_error(
        c,
        WebError::InvalidState("Destination WritableStream is closed"),
    )?;
    if !flag(c, pipe, PREVENT_CANCEL)? {
        shutdown_with_action(c, pipe, Action::CancelSource, error, true, error)
    } else {
        shutdown(c, pipe, true, error)
    }
}

fn watch_errored(
    c: &mut Context<'_>,
    stream: RootId,
    promise: RootId,
    action: Member,
    pipe: RootId,
    errored: bool,
) -> Done {
    if errored {
        let error = get(c, stream, STORED_ERROR)?;
        return errored_action(c, pipe, action, error);
    }
    upon(c, promise, None, Some(action), &[pipe]).map(drop)
}

pub(super) fn errored_action(
    c: &mut Context<'_>,
    pipe: RootId,
    action: Member,
    error: RootId,
) -> Done {
    let (prevented, shutdown_action) = if action == Member::SourceErrored {
        (flag(c, pipe, PREVENT_ABORT)?, Action::AbortDest)
    } else {
        (flag(c, pipe, PREVENT_CANCEL)?, Action::CancelSource)
    };
    if !prevented {
        return shutdown_with_action(c, pipe, shutdown_action, error, true, error);
    }
    shutdown(c, pipe, true, error)
}

pub(super) fn source_closed(c: &mut Context<'_>, pipe: RootId) -> Done {
    if !flag(c, pipe, PREVENT_CLOSE)? {
        let undefined = c.undefined();
        return shutdown_with_action(c, pipe, Action::CloseDest, undefined, false, undefined);
    }
    let undefined = c.undefined();
    shutdown(c, pipe, false, undefined)
}

pub(super) fn abort_algorithm(c: &mut Context<'_>, pipe: RootId) -> Done {
    let signal = get(c, pipe, SIGNAL)?;
    let error = get(c, signal, "reason")?;
    shutdown_with_action(c, pipe, Action::Signal, error, true, error)
}
