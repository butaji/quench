//! The byte controller's queue: responses, enqueue, and the reads served from the queue.

use super::*;

fn respond_internal(c: &mut Context<'_>, controller: RootId, written: usize) -> Done {
    let stream = stream_of(c, controller)?;
    let descriptor = first_pending(c, controller)?;
    invalidate_byob_request(c, controller)?;
    if state(c, stream)? == State::Closed {
        if written != 0 {
            return Err(throw(
                c,
                WebError::InvalidState("Controller is closed but view is not zero-length"),
            ));
        }
        respond_in_closed_state(c, controller, descriptor)?;
    } else {
        if written == 0 {
            return Err(throw(
                c,
                WebError::InvalidState("View cannot be zero-length"),
            ));
        }
        respond_in_readable_state(c, controller, written, descriptor)?;
    }
    call_pull_if_needed(c, controller)
}

/// `readableByteStreamControllerRespond(controller, bytesWritten)`.
pub(crate) fn respond(c: &mut Context<'_>, controller: RootId, written: RootId) -> Done {
    let stream = stream_of(c, controller)?;
    let descriptor = first_pending(c, controller)?;
    let count = c.to_number(written)?;
    if state(c, stream)? == State::Closed {
        if count != 0.0 {
            return Err(throw(c, WebError::ArgValue("bytesWritten", written)));
        }
    } else {
        if count == 0.0 {
            return Err(throw(c, WebError::ArgValue("bytesWritten", written)));
        }
        let filled = num(c, descriptor, desc::BYTES_FILLED)?;
        let length = num(c, descriptor, desc::BYTE_LENGTH)?;
        if filled + count > length {
            return Err(throw(c, WebError::ArgValueRange("bytesWritten", written)));
        }
    }
    let buffer = get(c, descriptor, desc::BUFFER)?;
    let buffer = transfer(c, buffer)?;
    put(c, descriptor, desc::BUFFER, buffer)?;
    respond_internal(c, controller, count as usize)
}

fn respond_in_closed_state(c: &mut Context<'_>, controller: RootId, descriptor: RootId) -> Done {
    if kind(c, descriptor)? == PullInto::None {
        shift_pending(c, controller)?;
    }
    let stream = stream_of(c, controller)?;
    if has_byob_reader(c, stream)? {
        let mut filled = Vec::new();
        for _ in 0..queued_requests(c, stream)? {
            filled.push(shift_pending(c, controller)?);
        }
        commit_all(c, stream, filled)?;
    }
    Ok(())
}

fn fill_head(c: &mut Context<'_>, descriptor: RootId, count: usize) -> Done {
    let filled = size(c, descriptor, desc::BYTES_FILLED)?;
    put_size(c, descriptor, desc::BYTES_FILLED, filled + count)
}

/// `readableByteStreamControllerEnqueue(controller, chunk)`.
pub(crate) fn enqueue(c: &mut Context<'_>, controller: RootId, chunk: RootId) -> Done {
    let stream = stream_of(c, controller)?;
    let parts =
        view_parts(c, chunk)?.ok_or_else(|| RootedError::host("byte enqueue of a non-view"))?;
    if flag(c, controller, CLOSE_REQUESTED)? || state(c, stream)? != State::Readable {
        return Ok(());
    }
    let transferred = transfer(c, parts.buffer)?;
    if pending_count(c, controller)? > 0 {
        detach_first_pending(c, controller)?;
    }
    enqueue_to_readers(c, controller, stream, transferred, &parts)?;
    call_pull_if_needed(c, controller)
}

/// Moves the first pending pull-into onto a fresh buffer, before a chunk is enqueued.
fn detach_first_pending(c: &mut Context<'_>, controller: RootId) -> Done {
    let first = first_pending(c, controller)?;
    let buffer = get(c, first, desc::BUFFER)?;
    if is_detached(c, buffer)? {
        return Err(throw(
            c,
            WebError::InvalidState("Destination ArrayBuffer is detached"),
        ));
    }
    invalidate_byob_request(c, controller)?;
    let buffer = transfer(c, buffer)?;
    put(c, first, desc::BUFFER, buffer)?;
    if kind(c, first)? == PullInto::None {
        enqueue_detached_pull_into(c, controller, first)?;
    }
    Ok(())
}

/// Hands the transferred chunk to the stream's reader, or queues it for later reads.
fn enqueue_to_readers(
    c: &mut Context<'_>,
    controller: RootId,
    stream: RootId,
    transferred: RootId,
    parts: &super::super::ViewParts,
) -> Done {
    if has_default_reader(c, stream)? {
        process_read_requests(c, controller)?;
        if queued_requests(c, stream)? == 0 {
            enqueue_chunk(c, controller, transferred, parts.offset, parts.length)?;
        } else {
            if pending_count(c, controller)? > 0 {
                shift_pending(c, controller)?;
            }
            let view = uint8_view(c, transferred, parts.offset, parts.length)?;
            fulfill_request(c, stream, view, Fulfillment::Chunk)?;
        }
    } else if has_byob_reader(c, stream)? {
        enqueue_chunk(c, controller, transferred, parts.offset, parts.length)?;
        let filled = process_pull_intos(c, controller)?;
        commit_all(c, stream, filled)?;
    } else {
        enqueue_chunk(c, controller, transferred, parts.offset, parts.length)?;
    }
    Ok(())
}

fn enqueue_cloned_chunk(
    c: &mut Context<'_>,
    controller: RootId,
    buffer: RootId,
    offset: usize,
    length: usize,
) -> Done {
    match super::super::attempt(slice(c, buffer, offset, offset + length))? {
        Ok(clone) => enqueue_chunk(c, controller, clone, 0, length),
        Err(failure) => {
            error(c, controller, failure)?;
            Err(c.throw(failure))
        }
    }
}

fn enqueue_chunk(
    c: &mut Context<'_>,
    controller: RootId,
    buffer: RootId,
    offset: usize,
    length: usize,
) -> Done {
    let entry = chunk_record(c, buffer, offset, length)?;
    let queue = get(c, controller, QUEUE)?;
    list::push(c, queue, entry)?;
    let total = num(c, controller, QUEUE_SIZE)?;
    put_num(c, controller, QUEUE_SIZE, total + length as f64)
}

fn enqueue_detached_pull_into(c: &mut Context<'_>, controller: RootId, descriptor: RootId) -> Done {
    let filled = size(c, descriptor, desc::BYTES_FILLED)?;
    if filled > 0 {
        let buffer = get(c, descriptor, desc::BUFFER)?;
        let offset = size(c, descriptor, desc::BYTE_OFFSET)?;
        enqueue_cloned_chunk(c, controller, buffer, offset, filled)?;
    }
    shift_pending(c, controller).map(drop)
}

/// `readableByteStreamControllerFillPullIntoDescriptorFromQueue(controller, desc)`.
pub(super) fn fill_from_queue(
    c: &mut Context<'_>,
    controller: RootId,
    descriptor: RootId,
) -> Result<bool, RootedError> {
    let buffer = get(c, descriptor, desc::BUFFER)?;
    let length = size(c, descriptor, desc::BYTE_LENGTH)?;
    let offset = size(c, descriptor, desc::BYTE_OFFSET)?;
    let filled = size(c, descriptor, desc::BYTES_FILLED)?;
    let minimum = size(c, descriptor, desc::MINIMUM_FILL)?;
    let element = size(c, descriptor, desc::ELEMENT_SIZE)?;
    let total = size(c, controller, QUEUE_SIZE)?;
    let max_copy = total.min(length - filled);
    let max_filled = filled + max_copy;
    let max_aligned = max_filled - max_filled % element;
    let mut remaining = max_copy;
    let mut ready = false;
    if max_aligned >= minimum {
        remaining = max_aligned - filled;
        ready = true;
    }
    let queue = get(c, controller, QUEUE)?;
    while remaining > 0 {
        remaining -= copy_from_head(c, controller, queue, descriptor, buffer, offset, remaining)?;
    }
    Ok(ready)
}

/// Copies from the queue's head chunk into the descriptor's buffer; returns the bytes copied.
fn copy_from_head(
    c: &mut Context<'_>,
    controller: RootId,
    queue: RootId,
    descriptor: RootId,
    buffer: RootId,
    offset: usize,
    remaining: usize,
) -> Result<usize, RootedError> {
    let head = list::peek(c, queue)?;
    let head_length = size(c, head, desc::BYTE_LENGTH)?;
    let head_offset = size(c, head, desc::BYTE_OFFSET)?;
    let count = remaining.min(head_length);
    let destination = offset + size(c, descriptor, desc::BYTES_FILLED)?;
    let source = get(c, head, desc::BUFFER)?;
    copy_bytes(c, buffer, destination, source, head_offset, count)?;
    if head_length == count {
        list::shift(c, queue)?;
    } else {
        put_size(c, head, desc::BYTE_OFFSET, head_offset + count)?;
        put_size(c, head, desc::BYTE_LENGTH, head_length - count)?;
    }
    let total = size(c, controller, QUEUE_SIZE)?;
    put_size(c, controller, QUEUE_SIZE, total - count)?;
    fill_head(c, descriptor, count)?;
    Ok(count)
}

fn process_pull_intos(c: &mut Context<'_>, controller: RootId) -> Result<Vec<RootId>, RootedError> {
    let mut filled = Vec::new();
    while pending_count(c, controller)? > 0 {
        if num(c, controller, QUEUE_SIZE)? == 0.0 {
            break;
        }
        let descriptor = first_pending(c, controller)?;
        if fill_from_queue(c, controller, descriptor)? {
            shift_pending(c, controller)?;
            filled.push(descriptor);
        }
    }
    Ok(filled)
}

fn respond_in_readable_state(
    c: &mut Context<'_>,
    controller: RootId,
    written: usize,
    descriptor: RootId,
) -> Done {
    let stream = stream_of(c, controller)?;
    let filled = size(c, descriptor, desc::BYTES_FILLED)?;
    let length = size(c, descriptor, desc::BYTE_LENGTH)?;
    if filled + written > length {
        return Err(throw(
            c,
            WebError::InvalidStateRange("The buffer size is invalid"),
        ));
    }
    fill_head(c, descriptor, written)?;
    if kind(c, descriptor)? == PullInto::None {
        enqueue_detached_pull_into(c, controller, descriptor)?;
        let filled = process_pull_intos(c, controller)?;
        return commit_all(c, stream, filled);
    }
    let filled = size(c, descriptor, desc::BYTES_FILLED)?;
    if filled < size(c, descriptor, desc::MINIMUM_FILL)? {
        return Ok(());
    }
    shift_pending(c, controller)?;
    let remainder = filled % size(c, descriptor, desc::ELEMENT_SIZE)?;
    if remainder > 0 {
        let end = size(c, descriptor, desc::BYTE_OFFSET)? + filled;
        let buffer = get(c, descriptor, desc::BUFFER)?;
        let rest = slice(c, buffer, end - remainder, end)?;
        let rest_length = buffer_length(c, rest);
        enqueue_chunk(c, controller, rest, 0, rest_length)?;
    }
    put_size(c, descriptor, desc::BYTES_FILLED, filled - remainder)?;
    let others = process_pull_intos(c, controller)?;
    commit(c, stream, descriptor)?;
    commit_all(c, stream, others)
}

/// `readableByteStreamControllerRespondWithNewView(controller, view)`.
pub(super) fn respond_with_new_view(c: &mut Context<'_>, controller: RootId, view: RootId) -> Done {
    let stream = stream_of(c, controller)?;
    let descriptor = first_pending(c, controller)?;
    let parts = view_parts(c, view)?.ok_or_else(|| RootedError::host("respond with a non-view"))?;
    let view_buffer_length = buffer_length(c, parts.buffer);
    if state(c, stream)? == State::Closed {
        if parts.length != 0 {
            return Err(throw(c, WebError::InvalidState("View is not zero-length")));
        }
    } else if parts.length == 0 {
        return Err(throw(c, WebError::InvalidState("View is zero-length")));
    }
    let offset = size(c, descriptor, desc::BYTE_OFFSET)?;
    let filled = size(c, descriptor, desc::BYTES_FILLED)?;
    let length = size(c, descriptor, desc::BYTE_LENGTH)?;
    let buffer_byte_length = size(c, descriptor, desc::BUFFER_BYTE_LENGTH)?;
    if offset + filled != parts.offset
        || filled + parts.length > length
        || buffer_byte_length != view_buffer_length
    {
        return Err(throw(c, WebError::ArgValueRange("view", view)));
    }
    let buffer = transfer(c, parts.buffer)?;
    put(c, descriptor, desc::BUFFER, buffer)?;
    respond_internal(c, controller, parts.length)
}

fn shift_pending(c: &mut Context<'_>, controller: RootId) -> Outcome {
    let pending = pending(c, controller)?;
    list::shift(c, pending)
}

/// `readableByteStreamControllerError(controller, error)`.
pub(crate) fn error(c: &mut Context<'_>, controller: RootId, failure: RootId) -> Done {
    let stream = stream_of(c, controller)?;
    if state(c, stream)? != State::Readable {
        return Ok(());
    }
    clear_pending(c, controller)?;
    reset_queue(c, controller)?;
    clear_algorithms(c, controller)?;
    readable::error(c, stream, failure)
}

pub(crate) fn cancel_steps(c: &mut Context<'_>, controller: RootId, reason: RootId) -> Outcome {
    clear_pending(c, controller)?;
    reset_queue(c, controller)?;
    let result = run_algorithm(c, controller, CANCEL, &[reason])?;
    clear_algorithms(c, controller)?;
    Ok(result)
}

fn fill_read_request(c: &mut Context<'_>, controller: RootId, request: RootId) -> Done {
    let queue = get(c, controller, QUEUE)?;
    let entry = list::shift(c, queue)?;
    let length = size(c, entry, desc::BYTE_LENGTH)?;
    let total = size(c, controller, QUEUE_SIZE)?;
    put_size(c, controller, QUEUE_SIZE, total - length)?;
    handle_queue_drain(c, controller)?;
    let buffer = get(c, entry, desc::BUFFER)?;
    let offset = size(c, entry, desc::BYTE_OFFSET)?;
    let view = uint8_view(c, buffer, offset, length)?;
    readable::chunk_steps(c, request, view)
}

fn process_read_requests(c: &mut Context<'_>, controller: RootId) -> Done {
    let stream = stream_of(c, controller)?;
    let reader = get(c, stream, super::super::readable::field::READER)?;
    let reader = slots(c, reader)?;
    let requests = get(c, reader, REQUESTS)?;
    while list::len(c, requests)? > 0 {
        if num(c, controller, QUEUE_SIZE)? == 0.0 {
            return Ok(());
        }
        let request = list::shift(c, requests)?;
        fill_read_request(c, controller, request)?;
    }
    Ok(())
}

/// `readableByteStreamControllerPullSteps(controller, readRequest)`.
pub(crate) fn pull_steps(c: &mut Context<'_>, controller: RootId, request: RootId) -> Done {
    let stream = stream_of(c, controller)?;
    if num(c, controller, QUEUE_SIZE)? > 0.0 {
        return fill_read_request(c, controller, request);
    }
    let auto_allocate = get(c, controller, AUTO_ALLOCATE)?;
    if !is_undefined(c, auto_allocate) {
        let array_buffer = super::super::intrinsic(c, key::ARRAY_BUFFER)?;
        match super::super::attempt(c.construct_rooted(
            array_buffer,
            array_buffer,
            &[auto_allocate],
        ))? {
            Ok(buffer) => {
                let chunk_size = c.to_number(auto_allocate)? as usize;
                let constructor = super::super::intrinsic(c, key::UINT8_ARRAY)?;
                let descriptor = record(c, &[desc::BUFFER, desc::CTOR], &[buffer, constructor])?;
                for (name, value) in [
                    (desc::BUFFER_BYTE_LENGTH, chunk_size),
                    (desc::BYTE_OFFSET, 0),
                    (desc::BYTE_LENGTH, chunk_size),
                    (desc::BYTES_FILLED, 0),
                    (desc::MINIMUM_FILL, 1),
                    (desc::ELEMENT_SIZE, 1),
                ] {
                    put_size(c, descriptor, name, value)?;
                }
                set_kind(c, descriptor, PullInto::Default)?;
                let pending = pending(c, controller)?;
                list::push(c, pending, descriptor)?;
            }
            Err(failure) => return readable::error_steps(c, request, failure),
        }
    }
    add_request(c, stream, request)?;
    call_pull_if_needed(c, controller)
}

/// The controller's `[kRelease]()`: only the first pending pull-into remains, detached.
pub(crate) fn release_steps(c: &mut Context<'_>, controller: RootId) -> Done {
    if pending_count(c, controller)? == 0 {
        return Ok(());
    }
    let first = first_pending(c, controller)?;
    set_kind(c, first, PullInto::None)?;
    let pending = list::new(c)?;
    list::push(c, pending, first)?;
    put(c, controller, PENDING, pending)
}
