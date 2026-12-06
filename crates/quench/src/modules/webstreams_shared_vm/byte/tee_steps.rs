//! The byte tee: its reader and branch pulls, cancellation, and the chunk steps.

use super::*;

// ---- The byte tee

/// `readableByteStreamTee(stream)`.
pub(crate) fn tee(c: &mut Context<'_>, stream: RootId) -> Outcome {
    let reader = readable::default_reader(c, stream)?;
    let reader = slots(c, reader)?;
    let cancel_promise = deferred(c)?;
    let tee = record(
        c,
        &[tee::STREAM, tee::READER, tee::CANCEL_PROMISE],
        &[stream, reader, cancel_promise],
    )?;
    for name in [
        tee::READING,
        tee::READ_AGAIN1,
        tee::READ_AGAIN2,
        tee::CANCELED1,
        tee::CANCELED2,
        tee::CANCEL_RESOLVED,
    ] {
        put_flag(c, tee, name, false)?;
    }
    let mut branches = Vec::new();
    for (name, pull, cancel_member) in [
        (tee::BRANCH1, Member::TeePull1, Member::TeeCancel1),
        (tee::BRANCH2, Member::TeePull2, Member::TeeCancel2),
    ] {
        let pull = function(c, pull, "", &[tee])?;
        let cancel_algorithm = function(c, cancel_member, "", &[tee])?;
        let branch = create_byte_readable(c, pull, cancel_algorithm)?;
        put(c, tee, name, branch)?;
        branches.push(get(c, branch, SELF)?);
    }
    forward_reader_error(c, tee, reader)?;
    c.array_rooted(&branches)
}

fn forward_reader_error(c: &mut Context<'_>, tee: RootId, reader: RootId) -> Done {
    let closed = get(c, reader, super::super::readable::field::CLOSED)?;
    upon(
        c,
        closed,
        None,
        Some(Member::TeeReaderError),
        &[tee, reader],
    )
    .map(drop)
}

pub(super) fn branch_controller(c: &mut Context<'_>, tee: RootId, second: bool) -> Outcome {
    readable::branch_controller(c, tee, if second { tee::BRANCH2 } else { tee::BRANCH1 })
}

pub(super) fn canceled(
    c: &mut Context<'_>,
    tee: RootId,
    second: bool,
) -> Result<bool, RootedError> {
    flag(
        c,
        tee,
        if second {
            tee::CANCELED2
        } else {
            tee::CANCELED1
        },
    )
}

fn pull_with_default_reader(c: &mut Context<'_>, tee: RootId) -> Done {
    let reader = get(c, tee, tee::READER)?;
    if num(c, reader, super::super::BRAND)? == Brand::ByobReader as usize as f64 {
        readable::reader_release(c, reader)?;
        let stream = get(c, tee, tee::STREAM)?;
        let fresh = readable::default_reader(c, stream)?;
        let fresh = slots(c, fresh)?;
        put(c, tee, tee::READER, fresh)?;
        forward_reader_error(c, tee, fresh)?;
    }
    let reader = get(c, tee, tee::READER)?;
    let request = new_request(
        c,
        ReadSteps::ByteTee,
        &[request::TEE, crate::modules::keys::KIND],
        &[tee],
    )?;
    readable::default_reader_read(c, reader, request)
}

fn pull_with_byob_reader(c: &mut Context<'_>, tee: RootId, view: RootId, second: bool) -> Done {
    let reader = get(c, tee, tee::READER)?;
    if num(c, reader, super::super::BRAND)? == Brand::DefaultReader as usize as f64 {
        readable::reader_release(c, reader)?;
        let stream = get(c, tee, tee::STREAM)?;
        let fresh = readable::byob_reader(c, stream)?;
        let fresh = slots(c, fresh)?;
        put(c, tee, tee::READER, fresh)?;
        forward_reader_error(c, tee, fresh)?;
    }
    let reader = get(c, tee, tee::READER)?;
    let branch = c.boolean(second);
    let request = new_request(
        c,
        ReadSteps::ByteTeeInto,
        &[request::TEE, request::BRANCH, crate::modules::keys::KIND],
        &[tee, branch],
    )?;
    byob_read(c, reader, view, 1, request)
}

pub(super) fn tee_pull(c: &mut Context<'_>, tee: RootId, second: bool) -> Outcome {
    if flag(c, tee, tee::READING)? {
        put_flag(
            c,
            tee,
            if second {
                tee::READ_AGAIN2
            } else {
                tee::READ_AGAIN1
            },
            true,
        )?;
        return resolved_undefined(c);
    }
    put_flag(c, tee, tee::READING, true)?;
    let controller = branch_controller(c, tee, second)?;
    let request = byob_request(c, controller)?;
    if super::super::is_nullish(c, request) {
        pull_with_default_reader(c, tee)?;
    } else {
        let request = slots(c, request)?;
        let view = get(c, request, VIEW)?;
        pull_with_byob_reader(c, tee, view, second)?;
    }
    resolved_undefined(c)
}

pub(super) fn tee_cancel(
    c: &mut Context<'_>,
    tee: RootId,
    reason: RootId,
    second: bool,
) -> Outcome {
    let (mine, reason_field, other) = if second {
        (tee::CANCELED2, tee::REASON2, tee::CANCELED1)
    } else {
        (tee::CANCELED1, tee::REASON1, tee::CANCELED2)
    };
    put_flag(c, tee, mine, true)?;
    put(c, tee, reason_field, reason)?;
    if flag(c, tee, other)? {
        let reason1 = get(c, tee, tee::REASON1)?;
        let reason2 = get(c, tee, tee::REASON2)?;
        let composite = c.array_rooted(&[reason1, reason2])?;
        let stream = get(c, tee, tee::STREAM)?;
        let result = cancel(c, stream, composite)?;
        readable::resolve_cancel(c, tee, result)?;
    }
    get(c, tee, tee::CANCEL_PROMISE)
}

/// A byte tee read's chunk steps: the work runs in a microtask, as in Node.
pub(crate) fn tee_chunk(c: &mut Context<'_>, request: RootId, chunk: RootId) -> Done {
    let task = function(c, Member::TeeChunk, "", &[request, chunk])?;
    c.queue_microtask_rooted(task, &[])
}

/// `cloneAsUint8Array(view)`.
fn clone_as_uint8(c: &mut Context<'_>, view: RootId) -> Outcome {
    let parts = view_parts(c, view)?.ok_or_else(|| RootedError::host("clone of a non-view"))?;
    let copy = slice(c, parts.buffer, parts.offset, parts.offset + parts.length)?;
    let length = buffer_length(c, copy);
    uint8_view(c, copy, 0, length)
}

pub(super) fn tee_chunk_task(c: &mut Context<'_>, request: RootId, chunk: RootId) -> Done {
    let tee = get(c, request, request::TEE)?;
    put_flag(c, tee, tee::READ_AGAIN1, false)?;
    put_flag(c, tee, tee::READ_AGAIN2, false)?;
    let into = readable::steps_kind(c, request)? == ReadSteps::ByteTeeInto;
    let second = into && flag(c, request, request::BRANCH)?;
    // The branch a BYOB read fills, and the other; a default read fills both alike.
    let (own, other) = (second, !second);
    let own_canceled = canceled(c, tee, own)?;
    let other_canceled = canceled(c, tee, other)?;
    if into {
        tee_byob_chunk(c, tee, chunk, (own, other), (own_canceled, other_canceled))?;
    } else {
        tee_default_chunk(c, tee, chunk)?;
    }
    put_flag(c, tee, tee::READING, false)?;
    if flag(c, tee, tee::READ_AGAIN1)? {
        tee_pull(c, tee, false)?;
    } else if flag(c, tee, tee::READ_AGAIN2)? {
        tee_pull(c, tee, true)?;
    }
    Ok(())
}

/// A BYOB tee read's chunk: the branch it fills is responded to, the other gets a clone.
fn tee_byob_chunk(
    c: &mut Context<'_>,
    tee: RootId,
    chunk: RootId,
    (own, other): (bool, bool),
    (own_canceled, other_canceled): (bool, bool),
) -> Done {
    if other_canceled {
        if !own_canceled {
            let controller = branch_controller(c, tee, own)?;
            respond_with_new_view(c, controller, chunk)?;
        }
        return Ok(());
    }
    let cloned = match super::super::attempt(clone_as_uint8(c, chunk))? {
        Ok(cloned) => cloned,
        Err(failure) => return fail_both_branches(c, tee, (own, other), failure),
    };
    if !own_canceled {
        let controller = branch_controller(c, tee, own)?;
        respond_with_new_view(c, controller, chunk)?;
    }
    let controller = branch_controller(c, tee, other)?;
    enqueue(c, controller, cloned)
}

/// A default tee read's chunk: each open branch gets it, the second one a clone.
fn tee_default_chunk(c: &mut Context<'_>, tee: RootId, chunk: RootId) -> Done {
    let canceled1 = canceled(c, tee, false)?;
    let canceled2 = canceled(c, tee, true)?;
    let mut second_chunk = chunk;
    if !canceled1 && !canceled2 {
        match super::super::attempt(clone_as_uint8(c, chunk))? {
            Ok(cloned) => second_chunk = cloned,
            Err(failure) => return fail_both_branches(c, tee, (false, true), failure),
        }
    }
    for (branch, canceled, value) in [(false, canceled1, chunk), (true, canceled2, second_chunk)] {
        if !canceled {
            let controller = branch_controller(c, tee, branch)?;
            enqueue(c, controller, value)?;
        }
    }
    Ok(())
}

/// A failed tee read: the branches error with `failure`, and the source is cancelled with it.
fn fail_both_branches(
    c: &mut Context<'_>,
    tee: RootId,
    branches: (bool, bool),
    failure: RootId,
) -> Done {
    for branch in [branches.0, branches.1] {
        let controller = branch_controller(c, tee, branch)?;
        error(c, controller, failure)?;
    }
    let stream = get(c, tee, tee::STREAM)?;
    let result = cancel(c, stream, failure)?;
    readable::resolve_cancel(c, tee, result)
}

/// A byte tee read's close steps; `chunk` is the view a BYOB read filled.
pub(crate) fn tee_close(c: &mut Context<'_>, request: RootId, chunk: RootId) -> Done {
    let tee = get(c, request, request::TEE)?;
    put_flag(c, tee, tee::READING, false)?;
    let into = readable::steps_kind(c, request)? == ReadSteps::ByteTeeInto;
    let second = into && flag(c, request, request::BRANCH)?;
    let (own, other) = (second, !second);
    let own_canceled = canceled(c, tee, own)?;
    let other_canceled = canceled(c, tee, other)?;
    for (branch, canceled) in [(own, own_canceled), (other, other_canceled)] {
        if !canceled {
            let controller = branch_controller(c, tee, branch)?;
            close(c, controller)?;
        }
    }
    if into {
        respond_byob_close(c, tee, chunk, (own, own_canceled), (other, other_canceled))?;
    } else {
        respond_default_close(c, tee)?;
    }
    if !own_canceled || !other_canceled {
        let undefined = c.undefined();
        readable::resolve_cancel(c, tee, undefined)?;
    }
    Ok(())
}

/// A BYOB tee read's close: the branch it filled gets the chunk, the other a zero-length response.
fn respond_byob_close(
    c: &mut Context<'_>,
    tee: RootId,
    chunk: RootId,
    (own, own_canceled): (bool, bool),
    (other, other_canceled): (bool, bool),
) -> Done {
    if is_undefined(c, chunk) {
        return Ok(());
    }
    if !own_canceled {
        let controller = branch_controller(c, tee, own)?;
        respond_with_new_view(c, controller, chunk)?;
    }
    let controller = branch_controller(c, tee, other)?;
    if !other_canceled {
        respond_zero_to_pending(c, controller)?;
    }
    Ok(())
}

/// A default tee read's close: both branches respond zero to their pending pull-intos.
fn respond_default_close(c: &mut Context<'_>, tee: RootId) -> Done {
    for branch in [false, true] {
        let controller = branch_controller(c, tee, branch)?;
        respond_zero_to_pending(c, controller)?;
    }
    Ok(())
}

/// Responds zero to a branch's pending pull-into, as a closing branch completes it.
fn respond_zero_to_pending(c: &mut Context<'_>, controller: RootId) -> Done {
    if pending_count(c, controller)? > 0 {
        let zero = c.number(0.0);
        respond(c, controller, zero)?;
    }
    Ok(())
}
