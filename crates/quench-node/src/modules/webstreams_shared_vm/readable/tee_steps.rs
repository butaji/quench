//! The default tee`s branches: the pull, the cancels, the chunk and close steps and the reader error, over the shared `tee` slots.

use super::*;

/// `cancelPromise.resolve(value)`, once.
pub(crate) fn resolve_cancel(c: &mut Context<'_>, tee: RootId, value: RootId) -> Done {
    if flag(c, tee, tee::CANCEL_RESOLVED)? {
        return Ok(());
    }
    put_flag(c, tee, tee::CANCEL_RESOLVED, true)?;
    let promise = get(c, tee, tee::CANCEL_PROMISE)?;
    c.resolve_promise_rooted(promise, value)
}

/// The branch controllers of a tee.
pub(crate) fn branch_controller(c: &mut Context<'_>, tee: RootId, branch: &str) -> Outcome {
    let stream = get(c, tee, branch)?;
    get(c, stream, CONTROLLER)
}

/// `readableStreamTee(stream, false)`: the two branches, as an array.
pub(crate) fn tee_stream(c: &mut Context<'_>, stream: RootId) -> Outcome {
    let controller = get(c, stream, CONTROLLER)?;
    if flag(c, controller, byte::field::BYTE)? {
        byte::tee(c, stream)
    } else {
        default_tee(c, stream)
    }
}

/// Whether the stream was read from or canceled.
pub(crate) fn is_disturbed(c: &mut Context<'_>, stream: RootId) -> Result<bool, RootedError> {
    flag(c, stream, DISTURBED)
}

/// `pullAlgorithm`, an async function.
pub(super) fn tee_pull(c: &mut Context<'_>, tee: RootId) -> Outcome {
    if !flag(c, tee, tee::READING)? {
        put_flag(c, tee, tee::READING, true)?;
        let reader = get(c, tee, tee::READER)?;
        let request = new_request(c, ReadSteps::Tee, &[request::TEE, KIND], &[tee])?;
        default_reader_read(c, reader, request)?;
    }
    resolved_undefined(c)
}

pub(super) fn tee_cancel(c: &mut Context<'_>, tee: RootId, reason: RootId, first: bool) -> Outcome {
    let (canceled, reason_field, other) = if first {
        (tee::CANCELED1, tee::REASON1, tee::CANCELED2)
    } else {
        (tee::CANCELED2, tee::REASON2, tee::CANCELED1)
    };
    put_flag(c, tee, canceled, true)?;
    put(c, tee, reason_field, reason)?;
    if flag(c, tee, other)? {
        let reason1 = get(c, tee, tee::REASON1)?;
        let reason2 = get(c, tee, tee::REASON2)?;
        let composite = c.array_rooted(&[reason1, reason2])?;
        let stream = get(c, tee, tee::STREAM)?;
        let result = cancel(c, stream, composite)?;
        resolve_cancel(c, tee, result)?;
    }
    get(c, tee, tee::CANCEL_PROMISE)
}

pub(super) fn tee_chunk(c: &mut Context<'_>, tee: RootId, chunk: RootId) -> Done {
    put_flag(c, tee, tee::READING, false)?;
    for (canceled, branch) in [
        (tee::CANCELED1, tee::BRANCH1),
        (tee::CANCELED2, tee::BRANCH2),
    ] {
        if !flag(c, tee, canceled)? {
            let controller = branch_controller(c, tee, branch)?;
            default_controller_enqueue(c, controller, chunk)?;
        }
    }
    Ok(())
}

pub(super) fn tee_close(c: &mut Context<'_>, tee: RootId) -> Done {
    put_flag(c, tee, tee::READING, false)?;
    let canceled1 = flag(c, tee, tee::CANCELED1)?;
    let canceled2 = flag(c, tee, tee::CANCELED2)?;
    for (canceled, branch) in [(canceled1, tee::BRANCH1), (canceled2, tee::BRANCH2)] {
        if !canceled {
            let controller = branch_controller(c, tee, branch)?;
            default_controller_close(c, controller)?;
        }
    }
    if !canceled1 || !canceled2 {
        let undefined = c.undefined();
        resolve_cancel(c, tee, undefined)?;
    }
    Ok(())
}

pub(super) fn tee_reader_error(c: &mut Context<'_>, tee: RootId, failure: RootId) -> Done {
    for branch in [tee::BRANCH1, tee::BRANCH2] {
        let controller = branch_controller(c, tee, branch)?;
        default_controller_error(c, controller, failure)?;
    }
    if !flag(c, tee, tee::CANCELED1)? || !flag(c, tee, tee::CANCELED2)? {
        let undefined = c.undefined();
        resolve_cancel(c, tee, undefined)?;
    }
    Ok(())
}
