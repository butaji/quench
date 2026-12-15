//! `WritableStreamDefaultController`: the queue of writes and close, the start and sink
//! algorithms, and the stream constructor that sets them up.

use super::stream::*;
use super::*;

pub(super) fn controller_write(
    c: &mut Context<'_>,
    controller: RootId,
    chunk: RootId,
    chunk_size: RootId,
) -> Done {
    if let Err(failure) =
        super::super::attempt(enqueue_with_size(c, controller, chunk, chunk_size))?
    {
        return error_if_needed(c, controller, failure);
    }
    update_writable_backpressure(c, controller)?;
    advance_queue_if_needed(c, controller)
}

pub(super) fn process_write(c: &mut Context<'_>, controller: RootId, chunk: RootId) -> Done {
    let stream = get(c, controller, STREAM)?;
    let requests = get(c, stream, WRITE_REQUESTS)?;
    let request = list::shift(c, requests)?;
    put(c, stream, IN_FLIGHT_WRITE, request)?;
    let object = get(c, controller, SELF)?;
    let written = run_algorithm(c, controller, WRITE, &[chunk, object])?;
    upon(
        c,
        written,
        Some(Member::WriteFulfilled),
        Some(Member::WriteRejected),
        &[controller],
    )
    .map(drop)
}

pub(super) fn process_close(c: &mut Context<'_>, controller: RootId) -> Done {
    let stream = get(c, controller, STREAM)?;
    let request = get(c, stream, CLOSE_REQUEST)?;
    put(c, stream, IN_FLIGHT_CLOSE, request)?;
    clear(c, stream, CLOSE_REQUEST)?;
    dequeue(c, controller)?;
    let closed = run_algorithm(c, controller, CLOSE, &[])?;
    clear_algorithms(c, controller)?;
    upon(
        c,
        closed,
        Some(Member::CloseFulfilled),
        Some(Member::CloseRejected),
        &[stream],
    )
    .map(drop)
}

pub(super) fn desired_size(c: &mut Context<'_>, controller: RootId) -> Result<f64, RootedError> {
    Ok(num(c, controller, HIGH_WATER_MARK)? - num(c, controller, QUEUE_SIZE)?)
}

pub(super) fn chunk_size(c: &mut Context<'_>, controller: RootId, chunk: RootId) -> Outcome {
    let size = get(c, controller, SIZE)?;
    if !c.is_callable_rooted(size)? {
        return Ok(c.number(1.0));
    }
    let undefined = c.undefined();
    match super::super::attempt(c.call_rooted(size, undefined, &[chunk]))? {
        Ok(value) => Ok(value),
        Err(failure) => {
            error_if_needed(c, controller, failure)?;
            Ok(c.number(1.0))
        }
    }
}

pub(crate) fn error_if_needed(c: &mut Context<'_>, controller: RootId, error: RootId) -> Done {
    let stream = get(c, controller, STREAM)?;
    if state(c, stream)? == State::Writable {
        controller_error(c, controller, error)?;
    }
    Ok(())
}

pub(super) fn controller_error(c: &mut Context<'_>, controller: RootId, error: RootId) -> Done {
    let stream = get(c, controller, STREAM)?;
    clear_algorithms(c, controller)?;
    start_erroring(c, stream, error)
}

pub(super) fn controller_close(c: &mut Context<'_>, controller: RootId) -> Done {
    let sentinel = close_sentinel(c)?;
    let zero = c.number(0.0);
    enqueue_with_size(c, controller, sentinel, zero)?;
    advance_queue_if_needed(c, controller)
}

/// Node's `kCloseSentinel`, the queue entry a close request is.
pub(super) fn close_sentinel(c: &mut Context<'_>) -> Outcome {
    let intrinsics = super::super::intrinsics(c)?;
    let sentinel = get(c, intrinsics, key::CLOSE_SENTINEL)?;
    if !is_undefined(c, sentinel) {
        return Ok(sentinel);
    }
    let sentinel = record(c, &[], &[])?;
    put(c, intrinsics, key::CLOSE_SENTINEL, sentinel)?;
    Ok(sentinel)
}

pub(super) fn clear_algorithms(c: &mut Context<'_>, controller: RootId) -> Done {
    for name in [WRITE, CLOSE, ABORT, SIZE] {
        clear(c, controller, name)?;
    }
    Ok(())
}

pub(super) fn backpressure(c: &mut Context<'_>, controller: RootId) -> Result<bool, RootedError> {
    Ok(desired_size(c, controller)? <= 0.0)
}

pub(super) fn advance_queue_if_needed(c: &mut Context<'_>, controller: RootId) -> Done {
    let stream = get(c, controller, STREAM)?;
    if !flag(c, controller, STARTED)? || present(c, stream, IN_FLIGHT_WRITE)? {
        return Ok(());
    }
    if state(c, stream)? == State::Erroring {
        return finish_erroring(c, stream);
    }
    if queue_length(c, controller)? == 0 {
        return Ok(());
    }
    let value = peek(c, controller)?;
    let sentinel = close_sentinel(c)?;
    if super::super::same(c, value, sentinel)? {
        process_close(c, controller)
    } else {
        process_write(c, controller, value)
    }
}

/// The controller record of `stream`, with its algorithms, queue and abort controller.
pub(super) fn attach_controller(
    c: &mut Context<'_>,
    stream: RootId,
    algorithms: &[(&str, RootId)],
    internal: bool,
    high_water_mark: f64,
    size: RootId,
) -> Result<(RootId, RootId), RootedError> {
    let queue = list::new(c)?;
    let family = crate::modules::events_shared_vm::event_family(c)?;
    let abort_controller_class = get(c, family, "abortControllerCtor")?;
    let abort_controller =
        c.construct_rooted(abort_controller_class, abort_controller_class, &[])?;
    let controller = record(
        c,
        &[STREAM, QUEUE, SIZE, ABORT_CONTROLLER],
        &[stream, queue, size, abort_controller],
    )?;
    for &(name, value) in algorithms {
        put(c, controller, name, value)?;
    }
    put_flag(c, controller, algorithm::INTERNAL, internal)?;
    put_num(c, controller, QUEUE_SIZE, 0.0)?;
    put_num(c, controller, HIGH_WATER_MARK, high_water_mark)?;
    put_flag(c, controller, STARTED, false)?;
    let object = instance(c, Brand::WritableController, controller)?;
    put(c, controller, SELF, object)?;
    put(c, stream, CONTROLLER, controller)?;
    Ok((controller, object))
}

/// `setupWritableStreamDefaultController`; `start` produces the start algorithm's result.
pub(super) fn setup_controller(
    c: &mut Context<'_>,
    stream: RootId,
    algorithms: &[(&str, RootId)],
    internal: bool,
    high_water_mark: f64,
    size: RootId,
    start: impl FnOnce(&mut Context<'_>, RootId) -> Outcome,
) -> Outcome {
    let (controller, object) =
        attach_controller(c, stream, algorithms, internal, high_water_mark, size)?;
    let stream_object = get(c, stream, SELF)?;
    let error_function = function(c, Member::ErrorFunction, "bound error", &[controller])?;
    set_error_function(c, stream_object, error_function)?;
    let backpressure = backpressure(c, controller)?;
    update_backpressure(c, stream, backpressure)?;
    let started = start(c, object)?;
    let promise = deferred(c)?;
    c.resolve_promise_rooted(promise, started)?;
    upon(
        c,
        promise,
        Some(Member::StartFulfilled),
        Some(Member::StartRejected),
        &[controller, stream],
    )?;
    Ok(controller)
}

/// `createWritableStream(start, write, close, abort, highWaterMark, size)` over internal
/// algorithms (host functions returning promises); `start` is the start algorithm's
/// result. Returns the stream's internal slots.
pub(crate) fn create_writable(
    c: &mut Context<'_>,
    start: RootId,
    write: RootId,
    close_algorithm: RootId,
    abort_algorithm: RootId,
    high_water_mark: f64,
    size: RootId,
) -> Outcome {
    let classes = super::super::classes(c)?;
    let class = get(c, classes, Brand::WritableStream.name())?;
    let prototype = get(c, class, "prototype")?;
    let object = c.object_rooted()?;
    c.set_prototype_rooted(object, prototype)?;
    let stream = initialize_stream(c, object)?;
    let algorithms = [
        (WRITE, write),
        (CLOSE, close_algorithm),
        (ABORT, abort_algorithm),
    ];
    setup_controller(
        c,
        stream,
        &algorithms,
        true,
        high_water_mark,
        size,
        |_, _| Ok(start),
    )?;
    Ok(stream)
}

pub(super) fn construct(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let sink = dictionary(c, args, 0, "sink", Dictionary::Objects)?;
    let strategy = dictionary(c, args, 1, "strategy", Dictionary::ObjectsAndNull)?;
    let kind = optional(c, sink, "type")?;
    if !is_undefined(c, kind) {
        return Err(throw(c, WebError::ArgValueRange("type", kind)));
    }
    let stream = initialize_stream(c, this)?;
    let nop = function(c, Member::Nop, "", &[])?;
    set_error_function(c, this, nop)?;
    let size = optional(c, strategy, SIZE)?;
    let size = size_algorithm(c, size)?;
    let high_water_mark = optional(c, strategy, HIGH_WATER_MARK)?;
    let high_water_mark = super::super::high_water_mark(c, high_water_mark, 1.0)?;
    let start = optional(c, sink, "start")?;
    let algorithms = sink_algorithms(c, sink)?;
    setup_controller(
        c,
        stream,
        &algorithms,
        false,
        high_water_mark,
        size,
        |c, controller| {
            if c.truthy_rooted(start)? {
                c.call_rooted(start, sink, &[controller])
            } else {
                Ok(c.undefined())
            }
        },
    )?;
    Ok(c.undefined())
}

/// The sink's `write`, `close` and `abort` callbacks; the `source` slot stays the sink itself.
pub(super) fn sink_algorithms(
    c: &mut Context<'_>,
    sink: RootId,
) -> Result<[(&'static str, RootId); 4], RootedError> {
    let mut algorithms = [
        (WRITE, sink),
        (CLOSE, sink),
        (ABORT, sink),
        (algorithm::SOURCE, sink),
    ];
    for (index, (member, name)) in [
        (WRITE, "sink.write"),
        (CLOSE, "sink.close"),
        (ABORT, "sink.abort"),
    ]
    .into_iter()
    .enumerate()
    {
        algorithms[index].1 = if super::super::is_nullish(c, sink) {
            c.undefined()
        } else {
            callback(c, sink, member, name)?
        };
    }
    Ok(algorithms)
}

/// Re-derives the writable stream's backpressure after its queue changed.
pub(super) fn update_writable_backpressure(c: &mut Context<'_>, controller: RootId) -> Done {
    let stream = get(c, controller, STREAM)?;
    if !close_queued_or_in_flight(c, stream)? && state(c, stream)? == State::Writable {
        let backpressure = backpressure(c, controller)?;
        update_backpressure(c, stream, backpressure)?;
    }
    Ok(())
}

/// The `WritableStreamDefaultController` members and the bound error function; `Nop` is the
/// group's last arm.
pub(super) fn controller_member(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
    member: Member,
) -> Outcome {
    match member {
        Member::ControllerConstruct => {
            crate::modules::util_shared_vm::require_new(c, Brand::WritableController.name(), None)?;
            Err(throw(c, WebError::IllegalConstructor))
        }
        Member::ControllerSignal => controller_signal(c, this),
        Member::ControllerError => {
            let controller = this_state(c, this, Brand::WritableController)?;
            let error = arg(c, args, 0);
            error_if_needed(c, controller, error)?;
            Ok(c.undefined())
        }
        Member::ControllerInspect => controller_inspect(c, this, args),
        Member::ErrorFunction => {
            let [controller] = captured(c)?;
            let error = arg(c, args, 0);
            error_if_needed(c, controller, error)?;
            Ok(c.undefined())
        }
        Member::Construct
        | Member::Locked
        | Member::Abort
        | Member::Close
        | Member::GetWriter
        | Member::Inspect
        | Member::IsErrored
        | Member::IsWritable
        | Member::WriterConstruct
        | Member::WriterClosed
        | Member::WriterDesiredSize
        | Member::WriterReady
        | Member::WriterAbort
        | Member::WriterClose
        | Member::WriterReleaseLock
        | Member::WriterWrite
        | Member::WriterInspect
        | Member::Nop
        | Member::StartFulfilled
        | Member::StartRejected
        | Member::WriteFulfilled
        | Member::WriteRejected
        | Member::CloseFulfilled
        | Member::CloseRejected
        | Member::AbortFulfilled
        | Member::AbortRejected => Ok(c.undefined()),
    }
}

pub(super) fn controller_signal(c: &mut Context<'_>, this: RootId) -> Outcome {
    let controller = this_state(c, this, Brand::WritableController)?;
    let abort_controller = get(c, controller, ABORT_CONTROLLER)?;
    get(c, abort_controller, "signal")
}

pub(super) fn controller_inspect(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let controller = this_state(c, this, Brand::WritableController)?;
    let stream = get(c, controller, STREAM)?;
    let stream = get(c, stream, SELF)?;
    let data = literal(c, &["stream"], &[stream])?;
    custom_inspect(c, this, Brand::WritableController.name(), data, args)
}

/// The start and write reactions: they settle the start algorithm and the in-flight write.
pub(super) fn controller_reaction(c: &mut Context<'_>, args: &[RootId], member: Member) -> Outcome {
    match member {
        Member::StartFulfilled => {
            let [controller] = captured(c)?;
            put_flag(c, controller, STARTED, true)?;
            advance_queue_if_needed(c, controller)?;
            Ok(c.undefined())
        }
        Member::StartRejected => {
            let [controller, stream] = captured(c)?;
            put_flag(c, controller, STARTED, true)?;
            let error = arg(c, args, 0);
            deal_with_rejection(c, stream, error)?;
            Ok(c.undefined())
        }
        Member::WriteFulfilled => {
            let [controller] = captured(c)?;
            let stream = get(c, controller, STREAM)?;
            finish_in_flight_write(c, stream)?;
            dequeue(c, controller)?;
            update_writable_backpressure(c, controller)?;
            advance_queue_if_needed(c, controller)?;
            Ok(c.undefined())
        }
        Member::Construct
        | Member::Locked
        | Member::Abort
        | Member::Close
        | Member::GetWriter
        | Member::Inspect
        | Member::IsErrored
        | Member::IsWritable
        | Member::WriterConstruct
        | Member::WriterClosed
        | Member::WriterDesiredSize
        | Member::WriterReady
        | Member::WriterAbort
        | Member::WriterClose
        | Member::WriterReleaseLock
        | Member::WriterWrite
        | Member::WriterInspect
        | Member::ControllerConstruct
        | Member::ControllerSignal
        | Member::ControllerError
        | Member::ControllerInspect
        | Member::ErrorFunction
        | Member::Nop
        | Member::WriteRejected
        | Member::CloseFulfilled
        | Member::CloseRejected
        | Member::AbortFulfilled
        | Member::AbortRejected => {
            let [controller] = captured(c)?;
            let stream = get(c, controller, STREAM)?;
            if state(c, stream)? == State::Writable {
                clear_algorithms(c, controller)?;
            }
            let error = arg(c, args, 0);
            finish_in_flight_write_with_error(c, stream, error)?;
            Ok(c.undefined())
        }
    }
}
