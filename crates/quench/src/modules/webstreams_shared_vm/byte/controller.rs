//! The byte controller's pull-into descriptors, close, and the pull loop.

use super::*;

pub(super) fn stream_of(c: &mut Context<'_>, controller: RootId) -> Outcome {
    get(c, controller, STREAM)
}

pub(super) fn pending(c: &mut Context<'_>, controller: RootId) -> Outcome {
    get(c, controller, PENDING)
}

pub(super) fn pending_count(c: &mut Context<'_>, controller: RootId) -> Result<usize, RootedError> {
    let pending = pending(c, controller)?;
    list::len(c, pending)
}

pub(super) fn first_pending(c: &mut Context<'_>, controller: RootId) -> Outcome {
    let pending = pending(c, controller)?;
    list::peek(c, pending)
}

/// Whether a close or enqueue may still happen: no close requested and the stream readable.
pub(crate) fn can_close(c: &mut Context<'_>, controller: RootId) -> Result<bool, RootedError> {
    let stream = stream_of(c, controller)?;
    Ok(!flag(c, controller, CLOSE_REQUESTED)? && state(c, stream)? == State::Readable)
}

/// `readableByteStreamControllerClose(controller)`.
pub(crate) fn close(c: &mut Context<'_>, controller: RootId) -> Done {
    let stream = stream_of(c, controller)?;
    if flag(c, controller, CLOSE_REQUESTED)? || state(c, stream)? != State::Readable {
        return Ok(());
    }
    if num(c, controller, QUEUE_SIZE)? > 0.0 {
        return put_flag(c, controller, CLOSE_REQUESTED, true);
    }
    if pending_count(c, controller)? > 0 {
        let first = first_pending(c, controller)?;
        if size(c, first, desc::BYTES_FILLED)? % size(c, first, desc::ELEMENT_SIZE)? != 0 {
            let failure = create_error(c, WebError::InvalidState("Partial read"))?;
            error(c, controller, failure)?;
            return Err(c.throw(failure));
        }
    }
    clear_algorithms(c, controller)?;
    readable::close(c, stream)
}

pub(super) fn commit(c: &mut Context<'_>, stream: RootId, descriptor: RootId) -> Done {
    let done = state(c, stream)? == State::Closed;
    let view = convert(c, descriptor)?;
    fulfill_request(c, stream, view, done)
}

pub(super) fn commit_all(c: &mut Context<'_>, stream: RootId, descriptors: Vec<RootId>) -> Done {
    for descriptor in descriptors {
        commit(c, stream, descriptor)?;
    }
    Ok(())
}

/// `readableByteStreamControllerConvertPullIntoDescriptor(desc)`.
fn convert(c: &mut Context<'_>, descriptor: RootId) -> Outcome {
    let filled = size(c, descriptor, desc::BYTES_FILLED)?;
    let length = size(c, descriptor, desc::BYTE_LENGTH)?;
    if filled > length {
        return Err(throw(
            c,
            WebError::InvalidStateRange("The buffer size is invalid"),
        ));
    }
    let element = size(c, descriptor, desc::ELEMENT_SIZE)?;
    let buffer = get(c, descriptor, desc::BUFFER)?;
    let buffer = transfer(c, buffer)?;
    let offset = size(c, descriptor, desc::BYTE_OFFSET)?;
    let constructor = get(c, descriptor, desc::CTOR)?;
    let node_buffer = super::super::intrinsic(c, key::BUFFER)?;
    if super::super::same(c, constructor, node_buffer)? {
        let view = uint8_view(c, buffer, offset, filled / element)?;
        let fast = crate::modules::buffer_shared_vm::fast_buffer(c)?;
        let prototype = get(c, fast, "prototype")?;
        c.set_prototype_rooted(view, prototype)?;
        return Ok(view);
    }
    construct_view(c, constructor, buffer, offset, filled / element)
}

pub(super) fn invalidate_byob_request(c: &mut Context<'_>, controller: RootId) -> Done {
    let current = get(c, controller, BYOB_REQUEST)?;
    if super::super::is_nullish(c, current) {
        return Ok(());
    }
    let request = slots(c, current)?;
    let undefined = c.undefined();
    let null = c.null();
    put(c, request, CONTROLLER, undefined)?;
    put(c, request, VIEW, null)?;
    put(c, controller, BYOB_REQUEST, null)
}

pub(super) fn clear_algorithms(c: &mut Context<'_>, controller: RootId) -> Done {
    let undefined = c.undefined();
    put(c, controller, PULL, undefined)?;
    put(c, controller, CANCEL, undefined)
}

pub(super) fn clear_pending(c: &mut Context<'_>, controller: RootId) -> Done {
    invalidate_byob_request(c, controller)?;
    let pending = list::new(c)?;
    put(c, controller, PENDING, pending)
}

fn should_call_pull(c: &mut Context<'_>, controller: RootId) -> Result<bool, RootedError> {
    let stream = stream_of(c, controller)?;
    if state(c, stream)? != State::Readable
        || flag(c, controller, CLOSE_REQUESTED)?
        || !flag(c, controller, STARTED)?
    {
        return Ok(false);
    }
    if (has_default_reader(c, stream)? || has_byob_reader(c, stream)?)
        && queued_requests(c, stream)? > 0
    {
        return Ok(true);
    }
    Ok(readable::desired_size(c, controller)?.is_some_and(|size| size > 0.0))
}

pub(super) fn handle_queue_drain(c: &mut Context<'_>, controller: RootId) -> Done {
    if num(c, controller, QUEUE_SIZE)? == 0.0 && flag(c, controller, CLOSE_REQUESTED)? {
        clear_algorithms(c, controller)?;
        let stream = stream_of(c, controller)?;
        return readable::close(c, stream);
    }
    call_pull_if_needed(c, controller)
}

pub(super) fn call_pull_if_needed(c: &mut Context<'_>, controller: RootId) -> Done {
    if !should_call_pull(c, controller)? {
        return Ok(());
    }
    if flag(c, controller, PULLING)? {
        return put_flag(c, controller, PULL_AGAIN, true);
    }
    put_flag(c, controller, PULLING, true)?;
    let object = get(c, controller, SELF)?;
    let pulled = run_algorithm(c, controller, PULL, &[object])?;
    upon(
        c,
        pulled,
        Some(Member::PullFulfilled),
        Some(Member::PullRejected),
        &[controller],
    )
    .map(drop)
}

/// The element size and constructor of the view a BYOB read fills.
fn view_type(
    c: &mut Context<'_>,
    view: RootId,
    data_view: bool,
) -> Result<(usize, RootId), RootedError> {
    if data_view {
        let constructor = super::super::intrinsic(c, key::DATA_VIEW)?;
        return Ok((1, constructor));
    }
    let constructor = get(c, view, "constructor")?;
    let element = get(c, constructor, "BYTES_PER_ELEMENT")?;
    let element = c.to_number(element)? as usize;
    Ok((element, constructor))
}

/// `readableByteStreamControllerPullInto(controller, view, min, readIntoRequest)`.
pub(super) fn pull_into(
    c: &mut Context<'_>,
    controller: RootId,
    view: RootId,
    minimum: usize,
    request: RootId,
) -> Done {
    let stream = stream_of(c, controller)?;
    let parts = view_parts(c, view)?.ok_or_else(|| RootedError::host("BYOB read of a non-view"))?;
    let (element, constructor) = view_type(c, view, parts.data_view)?;
    let buffer_byte_length = buffer_length(c, parts.buffer);
    let transferred = match super::super::attempt(transfer(c, parts.buffer))? {
        Ok(buffer) => buffer,
        Err(failure) => return readable::error_steps(c, request, failure),
    };
    let descriptor = byob_descriptor(
        c,
        transferred,
        constructor,
        &parts,
        buffer_byte_length,
        element,
        minimum,
    )?;
    settle_pull_into(c, controller, stream, descriptor, request)
}

/// Queues a pull-into behind the pending reads, or completes it from a closed stream or the queue.
fn settle_pull_into(
    c: &mut Context<'_>,
    controller: RootId,
    stream: RootId,
    descriptor: RootId,
    request: RootId,
) -> Done {
    let pending = pending(c, controller)?;
    if list::len(c, pending)? > 0 {
        list::push(c, pending, descriptor)?;
        return add_request(c, stream, request);
    }
    if state(c, stream)? == State::Closed {
        return close_pull_into(c, request, descriptor);
    }
    if num(c, controller, QUEUE_SIZE)? > 0.0 && fill_pull_into(c, controller, descriptor, request)?
    {
        return Ok(());
    }
    list::push(c, pending, descriptor)?;
    add_request(c, stream, request)?;
    call_pull_if_needed(c, controller)
}

/// A BYOB read of a closed stream completes with an empty view over the descriptor's buffer.
fn close_pull_into(c: &mut Context<'_>, request: RootId, descriptor: RootId) -> Done {
    let buffer = get(c, descriptor, desc::BUFFER)?;
    let constructor = get(c, descriptor, desc::CTOR)?;
    let offset = size(c, descriptor, desc::BYTE_OFFSET)?;
    let empty = construct_view(c, constructor, buffer, offset, 0)?;
    readable::close_steps(c, request, empty)
}

/// Completes a pull-into from the queue, or with the close error once the queue is drained;
/// `true` when the read is completed.
fn fill_pull_into(
    c: &mut Context<'_>,
    controller: RootId,
    descriptor: RootId,
    request: RootId,
) -> Result<bool, RootedError> {
    if fill_from_queue(c, controller, descriptor)? {
        let filled = convert(c, descriptor)?;
        handle_queue_drain(c, controller)?;
        readable::chunk_steps(c, request, filled)?;
        return Ok(true);
    }
    if flag(c, controller, CLOSE_REQUESTED)? {
        let failure = create_error(c, WebError::InvalidState("ReadableStream closed"))?;
        error(c, controller, failure)?;
        readable::error_steps(c, request, failure)?;
        return Ok(true);
    }
    Ok(false)
}

/// The pull-into descriptor a BYOB read queues, over the transferred buffer.
fn byob_descriptor(
    c: &mut Context<'_>,
    transferred: RootId,
    constructor: RootId,
    parts: &super::super::ViewParts,
    buffer_byte_length: usize,
    element: usize,
    minimum: usize,
) -> Outcome {
    let descriptor = record(c, &[desc::BUFFER, desc::CTOR], &[transferred, constructor])?;
    for (name, value) in [
        (desc::BUFFER_BYTE_LENGTH, buffer_byte_length),
        (desc::BYTE_OFFSET, parts.offset),
        (desc::BYTE_LENGTH, parts.length),
        (desc::BYTES_FILLED, 0),
        (desc::MINIMUM_FILL, minimum * element),
        (desc::ELEMENT_SIZE, element),
    ] {
        put_size(c, descriptor, name, value)?;
    }
    set_kind(c, descriptor, PullInto::Byob)?;
    Ok(descriptor)
}

/// The controller's `byobRequest`, made on demand from the first pending pull-into.
pub(super) fn byob_request(c: &mut Context<'_>, controller: RootId) -> Outcome {
    let current = get(c, controller, BYOB_REQUEST)?;
    if super::super::is_nullish(c, current) && pending_count(c, controller)? > 0 {
        let first = first_pending(c, controller)?;
        let buffer = get(c, first, desc::BUFFER)?;
        let offset = size(c, first, desc::BYTE_OFFSET)?;
        let filled = size(c, first, desc::BYTES_FILLED)?;
        let length = size(c, first, desc::BYTE_LENGTH)?;
        let view = uint8_view(c, buffer, offset + filled, length - filled)?;
        let request = record(c, &[CONTROLLER, VIEW], &[controller, view])?;
        let request = instance(c, Brand::ByobRequest, request)?;
        put(c, controller, BYOB_REQUEST, request)?;
        return Ok(request);
    }
    Ok(current)
}
