//! The default controller: its queue, its pulls and close, enqueue and error, and the stream algorithms it runs.

use super::*;

/// `setupReadableStreamDefaultController`: `start` runs the start algorithm on the
/// controller.
pub(super) fn setup_default_controller(
    c: &mut Context<'_>,
    stream: RootId,
    algorithms: &[(&str, RootId)],
    internal: bool,
    high_water_mark: f64,
    size: RootId,
    start: impl FnOnce(&mut Context<'_>, RootId) -> Outcome,
) -> Outcome {
    let queue = list::new(c)?;
    let controller = record(c, &[STREAM, QUEUE, SIZE], &[stream, queue, size])?;
    for &(name, value) in algorithms {
        put(c, controller, name, value)?;
    }
    put_flag(c, controller, algorithm::INTERNAL, internal)?;
    put_num(c, controller, QUEUE_SIZE, 0.0)?;
    put_num(c, controller, HIGH_WATER_MARK, high_water_mark)?;
    for name in [STARTED, CLOSE_REQUESTED, PULLING, PULL_AGAIN] {
        put_flag(c, controller, name, false)?;
    }
    let object = instance(c, Brand::DefaultController, controller)?;
    put(c, controller, SELF, object)?;
    put(c, stream, CONTROLLER, controller)?;
    let stream_object = get(c, stream, SELF)?;
    let error_function = function(c, Member::ErrorFunction, "bound error", &[controller])?;
    set_error_function(c, stream_object, error_function)?;
    let start_result = start(c, object)?;
    let start_promise = deferred(c)?;
    c.resolve_promise_rooted(start_promise, start_result)?;
    upon(
        c,
        start_promise,
        Some(Member::StartFulfilled),
        Some(Member::StartRejected),
        &[controller],
    )?;
    Ok(controller)
}

/// `createReadableStream(start, pull, cancel, highWaterMark, size)` over internal
/// algorithms: `start` is the start algorithm's result, `pull` and `cancel` host functions
/// returning promises. Returns the stream's internal slots.
pub(crate) fn create_readable(
    c: &mut Context<'_>,
    start: RootId,
    pull: RootId,
    cancel: RootId,
    high_water_mark: f64,
    size: RootId,
) -> Outcome {
    let stream = create_readable_shell(c)?;
    setup_default_controller(
        c,
        stream,
        &[(PULL, pull), (CANCEL, cancel)],
        true,
        high_water_mark,
        size,
        |_, _| Ok(start),
    )?;
    Ok(stream)
}

/// A new ReadableStream without a controller (`InternalReadableStream`'s first steps).
pub(crate) fn create_readable_shell(c: &mut Context<'_>) -> Outcome {
    let classes = classes(c)?;
    let class = get(c, classes, Brand::ReadableStream.name())?;
    let prototype = get(c, class, "prototype")?;
    let object = c.object_rooted()?;
    c.set_prototype_rooted(object, prototype)?;
    initialize_stream(c, object)
}

pub(crate) fn can_close_or_enqueue(
    c: &mut Context<'_>,
    controller: RootId,
) -> Result<bool, RootedError> {
    if flag(c, controller, CLOSE_REQUESTED)? {
        return Ok(false);
    }
    let stream = get(c, controller, STREAM)?;
    Ok(state(c, stream)? == State::Readable)
}

/// The desired size of a default or byte controller: `None` when errored.
pub(crate) fn desired_size(
    c: &mut Context<'_>,
    controller: RootId,
) -> Result<Option<f64>, RootedError> {
    let stream = get(c, controller, STREAM)?;
    Ok(match state(c, stream)? {
        State::Errored => None,
        State::Closed => Some(0.0),
        State::Readable => {
            Some(num(c, controller, HIGH_WATER_MARK)? - num(c, controller, QUEUE_SIZE)?)
        }
    })
}

pub(crate) fn desired_size_value(c: &mut Context<'_>, controller: RootId) -> Outcome {
    Ok(match desired_size(c, controller)? {
        Some(size) => c.number(size),
        None => c.null(),
    })
}
fn clear_algorithms(c: &mut Context<'_>, controller: RootId) -> Done {
    let undefined = c.undefined();
    for name in [PULL, CANCEL, SIZE] {
        put(c, controller, name, undefined)?;
    }
    Ok(())
}

/// `resetQueue(controller)`.
pub(crate) fn reset_queue(c: &mut Context<'_>, controller: RootId) -> Done {
    let queue = list::new(c)?;
    put(c, controller, QUEUE, queue)?;
    put_num(c, controller, QUEUE_SIZE, 0.0)
}

/// `enqueueValueWithSize(controller, value, size)`.
pub(crate) fn enqueue_with_size(
    c: &mut Context<'_>,
    controller: RootId,
    value: RootId,
    size: RootId,
) -> Done {
    let number = c.to_number(size)?;
    if number.is_nan() || number < 0.0 || number == f64::INFINITY {
        let size = c.number(number);
        return Err(throw(c, WebError::ArgValueRange("size", size)));
    }
    let size = c.number(number);
    let entry = record(c, &[VALUE, SIZE], &[value, size])?;
    let queue = get(c, controller, QUEUE)?;
    list::push(c, queue, entry)?;
    let total = num(c, controller, QUEUE_SIZE)?;
    put_num(c, controller, QUEUE_SIZE, total + number)
}

/// `dequeueValue(controller)`.
pub(crate) fn dequeue(c: &mut Context<'_>, controller: RootId) -> Outcome {
    let queue = get(c, controller, QUEUE)?;
    let entry = list::shift(c, queue)?;
    let size = num(c, entry, SIZE)?;
    let total = num(c, controller, QUEUE_SIZE)?;
    put_num(c, controller, QUEUE_SIZE, (total - size).max(0.0))?;
    get(c, entry, VALUE)
}

pub(crate) fn peek(c: &mut Context<'_>, controller: RootId) -> Outcome {
    let queue = get(c, controller, QUEUE)?;
    let entry = list::peek(c, queue)?;
    get(c, entry, VALUE)
}

pub(crate) fn queue_length(c: &mut Context<'_>, controller: RootId) -> Result<usize, RootedError> {
    let queue = get(c, controller, QUEUE)?;
    list::len(c, queue)
}

/// `readableStreamDefaultControllerClose(controller)`.
pub(crate) fn default_controller_close(c: &mut Context<'_>, controller: RootId) -> Done {
    if !can_close_or_enqueue(c, controller)? {
        return Ok(());
    }
    put_flag(c, controller, CLOSE_REQUESTED, true)?;
    if queue_length(c, controller)? == 0 {
        clear_algorithms(c, controller)?;
        let stream = get(c, controller, STREAM)?;
        close(c, stream)?;
    }
    Ok(())
}

/// `readableStreamDefaultControllerEnqueue(controller, chunk)`.
pub(crate) fn default_controller_enqueue(
    c: &mut Context<'_>,
    controller: RootId,
    chunk: RootId,
) -> Done {
    if !can_close_or_enqueue(c, controller)? {
        return Ok(());
    }
    let stream = get(c, controller, STREAM)?;
    if is_locked(c, stream)? && queued_requests(c, stream)? > 0 {
        fulfill_request(c, stream, chunk, Fulfillment::Chunk)?;
    } else {
        let size = get(c, controller, SIZE)?;
        let sized = if is_undefined(c, size) {
            let one = c.number(1.0);
            Ok(one)
        } else {
            let undefined = c.undefined();
            c.call_rooted(size, undefined, &[chunk])
        };
        let enqueued = sized.and_then(|size| enqueue_with_size(c, controller, chunk, size));
        if let Err(failure) = enqueued {
            if let Some(exception) = failure.exception {
                default_controller_error(c, controller, exception)?;
            }
            return Err(failure);
        }
    }
    call_pull_if_needed(c, controller)
}

/// `readableStreamDefaultControllerError(controller, error)`.
pub(crate) fn default_controller_error(
    c: &mut Context<'_>,
    controller: RootId,
    failure: RootId,
) -> Done {
    let stream = get(c, controller, STREAM)?;
    if state(c, stream)? == State::Readable {
        reset_queue(c, controller)?;
        clear_algorithms(c, controller)?;
        error(c, stream, failure)?;
    }
    Ok(())
}

pub(crate) fn has_backpressure(
    c: &mut Context<'_>,
    controller: RootId,
) -> Result<bool, RootedError> {
    Ok(!should_call_pull(c, controller)?)
}
fn should_call_pull(c: &mut Context<'_>, controller: RootId) -> Result<bool, RootedError> {
    if !can_close_or_enqueue(c, controller)? || !flag(c, controller, STARTED)? {
        return Ok(false);
    }
    let stream = get(c, controller, STREAM)?;
    if is_locked(c, stream)? && queued_requests(c, stream)? > 0 {
        return Ok(true);
    }
    Ok(desired_size(c, controller)?.is_some_and(|size| size > 0.0))
}

pub(super) fn call_pull_if_needed(c: &mut Context<'_>, controller: RootId) -> Done {
    let due = should_call_pull(c, controller)?;
    pull_when(
        c,
        controller,
        due,
        [Member::PullFulfilled, Member::PullRejected],
    )
}

/// `ReadableStream[Byte|Default]ControllerCallPullIfNeeded` once the controller's own
/// `ShouldCallPull` decided `due`: one pull runs at a time, a request during it marks the pull
/// to run again, and the pull's promise settles into `reactions` (fulfilled, rejected).
pub(crate) fn pull_when<M: crate::modules::host_members::Members>(
    c: &mut Context<'_>,
    controller: RootId,
    due: bool,
    [fulfilled, rejected]: [M; 2],
) -> Done {
    if !due {
        return Ok(());
    }
    if flag(c, controller, PULLING)? {
        return put_flag(c, controller, PULL_AGAIN, true);
    }
    put_flag(c, controller, PULLING, true)?;
    let object = get(c, controller, SELF)?;
    let pulled = run_algorithm(c, controller, PULL, &[object])?;
    upon(c, pulled, Some(fulfilled), Some(rejected), &[controller]).map(drop)
}

pub(super) fn default_cancel_steps(
    c: &mut Context<'_>,
    controller: RootId,
    reason: RootId,
) -> Outcome {
    reset_queue(c, controller)?;
    let result = run_algorithm(c, controller, CANCEL, &[reason])?;
    clear_algorithms(c, controller)?;
    Ok(result)
}

pub(super) fn default_pull_steps(c: &mut Context<'_>, controller: RootId, request: RootId) -> Done {
    let stream = get(c, controller, STREAM)?;
    if queue_length(c, controller)? > 0 {
        let chunk = dequeue(c, controller)?;
        if flag(c, controller, CLOSE_REQUESTED)? && queue_length(c, controller)? == 0 {
            clear_algorithms(c, controller)?;
            close(c, stream)?;
        } else {
            call_pull_if_needed(c, controller)?;
        }
        return chunk_steps(c, request, chunk);
    }
    add_request(c, stream, request)?;
    call_pull_if_needed(c, controller)
}

/// Errors when the controller's stream can no longer close or enqueue.
pub(super) fn ensure_open(c: &mut Context<'_>, controller: RootId) -> Done {
    if !can_close_or_enqueue(c, controller)? {
        return Err(throw(
            c,
            WebError::InvalidState("Controller is already closed"),
        ));
    }
    Ok(())
}
