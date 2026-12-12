//! `internal/streams/pipeline`: `pipeline(...streams, callback)` and its promise form. This
//! module wires the stages together; the record and completion, the stage callbacks, each
//! pipe, the promise form and `pumpToNode` (`pump`, `iterate`) are its children.

#[path = "pipeline/complete.rs"]
mod complete;
#[path = "pipeline/iterate.rs"]
mod iterate;
#[path = "pipeline/link.rs"]
mod link;
#[path = "pipeline/promises.rs"]
mod promises;
#[path = "pipeline/pump.rs"]
mod pump;
#[path = "pipeline/stage.rs"]
mod stage;

pub(crate) use complete::{abort, add_finishes, finish, finish_only_handle_error, on_error};
pub(crate) use iterate::{pump_body_failed, pump_result, pump_sync_value};
pub(crate) use link::{destination_closed, end_destination, source_done};
pub(crate) use promises::{promises_pipeline, promises_pipeline_settle};
pub(crate) use pump::{pump_closed, pump_ended, pump_failed, pump_next, pump_resume};
pub(crate) use stage::{
    remove_error_listener, stage_closed, stage_destroy, stage_settled, value, value_failed,
};

use link::{pipe, PIPE_FINISHES};
use pump::pump;
use stage::destroyer;

use super::errors::{self, StreamError};
use super::utils::{self, is_iterable, is_node_stream, is_readable_node_stream};
use super::{intrinsic, next_tick, on, put_bool, put_number, Class, Slot};
use crate::modules::js::{arg, call_method, closure, get, is_nullish, put, Context, Outcome};
use crate::modules::js::THIRD_ARGUMENT;
use quench_runtime::{RootId, RootedError};

/// `pipeline(...streams, callback)`.
pub(crate) fn pipeline(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let callback = arg(c, args, args.len().saturating_sub(1));
    if !c.is_callable_rooted(callback)? {
        return Err(super::super::util_shared_vm::argument_type_error(
            c,
            callback,
            "streams[stream.length - 1]",
            "function",
        )?);
    }
    let streams = c.array_rooted(&args[..args.len() - 1])?;
    let undefined = c.undefined();
    run(c, streams, callback, undefined)
}

/// `pipelineImpl(streams, callback, opts)`, as the pipeline module exports it.
pub(crate) fn pipeline_impl(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let (streams, callback, options) =
        (arg(c, args, 0), arg(c, args, 1), arg(c, args, THIRD_ARGUMENT));
    run(c, streams, callback, options)
}

/// `pipeline()` joins at least a source and a destination.
const MIN_PIPELINE_STAGES: usize = 2;

fn run(c: &mut Context<'_>, streams: RootId, callback: RootId, options: RootId) -> Outcome {
    let mut stages = c.array_like_values_rooted(streams)?;
    if stages.len() == 1 && c.is_array_rooted(stages[0])? {
        stages = c.array_like_values_rooted(stages[0])?;
    }
    if stages.len() < MIN_PIPELINE_STAGES {
        return Err(errors::throw(c, StreamError::MissingArgs("streams")));
    }
    let outer_signal = super::state::option(c, options, "signal")?;
    super::super::util_shared_vm::validate_abort_signal(c, outer_signal, "options.signal")?;
    let record = new_record(c, callback, outer_signal)?;
    let end_option = super::state::option(c, options, "end")?;
    let no = c.boolean(false);
    let ends_last = !c.strict_equal_rooted(end_option, no)?;
    let count = stages.len();
    let mut current = c.undefined();
    for (index, stream) in stages.into_iter().enumerate() {
        current = attach_stage(c, record, current, stream, index, count, ends_last)?;
    }
    abort_if_aborted(c, record, outer_signal)?;
    Ok(current)
}

/// The pipeline's shared record: its callback, its completion state, the `finish` closures
/// its stages call, and the listener on an outer signal that aborts it.
fn new_record(c: &mut Context<'_>, callback: RootId, outer_signal: RootId) -> Outcome {
    let record = c.null_object_rooted()?;
    put(c, record, "callback", callback)?;
    put_bool(c, record, "called", false)?;
    let undefined = c.undefined();
    put(c, record, "error", undefined)?;
    put(c, record, "value", undefined)?;
    let destroys = c.array_rooted(&[])?;
    put(c, record, "destroys", destroys)?;
    let last_cleanup = c.array_rooted(&[])?;
    put(c, record, "lastStreamCleanup", last_cleanup)?;
    put_number(c, record, "finishCount", 0.0)?;
    put(c, record, "outerSignal", outer_signal)?;
    let finish = closure(
        c,
        crate::host::shared_vm::operation!("streamPipelineFinish"),
        "finish",
        &[record],
    )?;
    put(c, record, "finish", finish)?;
    let finish_only = closure(
        c,
        crate::host::shared_vm::operation!("streamPipelineFinishOnlyHandleError"),
        "finishOnlyHandleError",
        &[record],
    )?;
    put(c, record, "finishOnly", finish_only)?;
    listen_outer_signal(c, record, outer_signal)?;
    Ok(record)
}

/// Aborts the pipeline when `outer_signal` is, keeping the listener's disposal in the record.
fn listen_outer_signal(
    c: &mut Context<'_>,
    record: RootId,
    outer_signal: RootId,
) -> Result<(), RootedError> {
    if c.truthy_rooted(outer_signal)? {
        let abort = closure(
            c,
            crate::host::shared_vm::operation!("streamPipelineAbort"),
            "abort",
            &[record],
        )?;
        let disposable = utils::add_abort_listener(c, outer_signal, abort)?;
        put(c, record, "disposable", disposable)?;
    }
    Ok(())
}

/// Wires stage `index` of `count` into the pipeline, reading from `previous`, and returns the
/// stream the next stage reads.
fn attach_stage(
    c: &mut Context<'_>,
    record: RootId,
    previous: RootId,
    stream: RootId,
    index: usize,
    count: usize,
    ends_last: bool,
) -> Outcome {
    let reading = index < count - 1;
    let writing = index > 0;
    let end = reading || ends_last;
    let last = index == count - 1;
    if is_node_stream(c, stream)? {
        watch_stage(c, record, stream, reading, writing, end, last)?;
    }
    if index == 0 {
        return source(c, record, stream);
    }
    if c.is_callable_rooted(stream)? {
        function_stage(c, record, previous, stream, index, reading, end, last)
    } else if is_node_stream(c, stream)? {
        node_stage(c, record, previous, stream, end, last)?;
        Ok(stream)
    } else if utils::is_web_stream(c, stream)? {
        web_stage(c, record, previous, stream, end)?;
        Ok(stream)
    } else {
        Err(unsupported_body(c, stream)?)
    }
}

/// A Node stream stage's error handling: its `destroy` when the pipeline ends it, an error
/// listener, and the removal of that listener for a last readable stage.
fn watch_stage(
    c: &mut Context<'_>,
    record: RootId,
    stream: RootId,
    reading: bool,
    writing: bool,
    end: bool,
    last: bool,
) -> Result<(), RootedError> {
    if end {
        let cleanup = destroyer(c, record, stream, reading, writing)?;
        if last && utils::is_readable(c, stream)? == Some(true) {
            push_cleanup(c, record, cleanup)?;
        }
    }
    let on_error = closure(
        c,
        crate::host::shared_vm::operation!("streamPipelineOnError"),
        "onError",
        &[record],
    )?;
    on(c, stream, "error", on_error)?;
    if last && utils::is_readable(c, stream)? == Some(true) {
        let remove = closure(
            c,
            crate::host::shared_vm::operation!("streamPipelineRemoveErrorListener"),
            "",
            &[stream, on_error],
        )?;
        push_cleanup(c, record, remove)?;
    }
    Ok(())
}

/// Schedules the pipeline's abort when either its own or its outer signal is aborted already.
fn abort_if_aborted(
    c: &mut Context<'_>,
    record: RootId,
    outer_signal: RootId,
) -> Result<(), RootedError> {
    let signal = get(c, record, "signal")?;
    if is_aborted(c, signal)? || is_aborted(c, outer_signal)? {
        let abort = closure(
            c,
            crate::host::shared_vm::operation!("streamPipelineAbort"),
            "abort",
            &[record],
        )?;
        next_tick(c, abort, &[])?;
    }
    Ok(())
}

/// Whether `signal` is present and aborted.
fn is_aborted(c: &mut Context<'_>, signal: RootId) -> Result<bool, RootedError> {
    if is_nullish(c, signal) {
        return Ok(false);
    }
    let aborted = get(c, signal, "aborted")?;
    c.truthy_rooted(aborted)
}

/// `Duplex.from(body)` for a value no stage kind accepts.
fn unsupported_body(c: &mut Context<'_>, body: RootId) -> Result<RootedError, RootedError> {
    let expected = "of type function or an instance of Blob, ReadableStream, WritableStream, Stream, Iterable, AsyncIterable, or Promise or { readable, writable } pair";
    let error = errors::invalid_argument_type(c, body, "body", expected)?;
    Ok(c.throw(error))
}

fn push_cleanup(c: &mut Context<'_>, record: RootId, cleanup: RootId) -> Result<(), RootedError> {
    let list = get(c, record, "lastStreamCleanup")?;
    call_method(c, list, "push", &[cleanup]).map(drop)
}

/// The `{ signal }` a function stage receives, from the pipeline's own controller.
fn stage_options(c: &mut Context<'_>, record: RootId) -> Outcome {
    let mut signal = get(c, record, "signal")?;
    if is_nullish(c, signal) {
        let global = c.global_root()?;
        // A lazy global read by name: its initializer is linked with this read.
        let _ = crate::host::shared_vm::operation!("eventGlobalsInitialize");
        let class = get(c, global, "AbortController")?;
        let controller = c.construct_rooted(class, class, &[])?;
        put(c, record, "controller", controller)?;
        signal = get(c, controller, "signal")?;
        put(c, record, "signal", signal)?;
    }
    let options = c.object_rooted()?;
    put(c, options, "signal", signal)?;
    Ok(options)
}

/// The first stage: a source function's iterable, or the source itself.
fn source(c: &mut Context<'_>, record: RootId, stream: RootId) -> Outcome {
    if c.is_callable_rooted(stream)? {
        let options = stage_options(c, record)?;
        let undefined = c.undefined();
        let produced = c.call_rooted(stream, undefined, &[options])?;
        if !is_iterable(c, produced, None)? {
            return Err(errors::throw(
                c,
                StreamError::InvalidReturnValue(
                    "Iterable, AsyncIterable or Stream",
                    "source".to_owned(),
                    produced,
                ),
            ));
        }
        return Ok(produced);
    }
    if is_iterable(c, stream, None)?
        || is_readable_node_stream(c, stream, false)?
        || utils::is_transform_stream(c, stream)?
    {
        return Ok(stream);
    }
    Err(unsupported_body(c, stream)?)
}

/// `makeAsyncIterable(val)`.
fn async_iterable(c: &mut Context<'_>, value: RootId) -> Outcome {
    if is_iterable(c, value, None)? {
        return Ok(value);
    }
    if is_readable_node_stream(c, value, false)? {
        let readable = intrinsic(c, |i| i.class(Class::Readable))?;
        let prototype = get(c, readable, "prototype")?;
        let key = intrinsic(c, |i| i.slot(Slot::AsyncIterator))?;
        let method = c.get_property_rooted(prototype, key)?;
        return c.call_rooted(method, value, &[]);
    }
    let error = errors::invalid_argument_type(
        c,
        value,
        "val",
        "an instance of Readable, Iterable, or AsyncIterable",
    )?;
    Err(c.throw(error))
}

/// A function stage: its input is the previous stage, its output what the function produced
/// (a readable's iterable), or a PassThrough the produced value is pumped into.
#[allow(clippy::too_many_arguments)]
fn function_stage(
    c: &mut Context<'_>,
    record: RootId,
    previous: RootId,
    stage: RootId,
    index: usize,
    reading: bool,
    end: bool,
    last: bool,
) -> Outcome {
    let input = stage_input(c, previous)?;
    let options = stage_options(c, record)?;
    let undefined = c.undefined();
    let produced = c.call_rooted(stage, undefined, &[input, options])?;
    if reading {
        return read_output(c, produced, index);
    }
    let destination = passthrough_destination(c)?;
    settle_produced(c, record, produced, destination, end)?;
    let cleanup = destroyer(c, record, destination, false, true)?;
    if last {
        push_cleanup(c, record, cleanup)?;
    }
    Ok(destination)
}

/// The input a function stage reads: a transform's readable side, or the previous stage.
fn stage_input(c: &mut Context<'_>, previous: RootId) -> Outcome {
    if utils::is_transform_stream(c, previous)? {
        let readable = get(c, previous, "readable")?;
        return async_iterable(c, readable);
    }
    async_iterable(c, previous)
}

/// The value a reading function stage returns: an async iterable.
fn read_output(c: &mut Context<'_>, produced: RootId, index: usize) -> Outcome {
    if !is_iterable(c, produced, Some(true))? {
        return Err(errors::throw(
            c,
            StreamError::InvalidReturnValue(
                "AsyncIterable",
                format!("transform[{}]", index - 1),
                produced,
            ),
        ));
    }
    Ok(produced)
}

/// The object-mode PassThrough a writing function stage's output goes into.
fn passthrough_destination(c: &mut Context<'_>) -> Outcome {
    let pass_through = intrinsic(c, |i| i.class(Class::PassThrough))?;
    let options = c.object_rooted()?;
    put_bool(c, options, "objectMode", true)?;
    c.construct_rooted(pass_through, pass_through, &[options])
}

/// Pumps what a writing function stage produced into `destination`: a thenable settles it,
/// an iterable is pumped into it.
fn settle_produced(
    c: &mut Context<'_>,
    record: RootId,
    produced: RootId,
    destination: RootId,
    end: bool,
) -> Result<(), RootedError> {
    let then = if is_nullish(c, produced) {
        c.undefined()
    } else {
        get(c, produced, "then")?
    };
    if c.is_callable_rooted(then)? {
        settle_promise(c, record, produced, then, destination, end)
    } else if is_iterable(c, produced, Some(true))? {
        add_finishes(c, record, 1.0)?;
        let finish = get(c, record, "finish")?;
        pump(c, produced, destination, finish, end)
    } else {
        Err(errors::throw(
            c,
            StreamError::InvalidReturnValue(
                "AsyncIterable or Promise",
                "destination".to_owned(),
                produced,
            ),
        ))
    }
}

/// A thenable's settlement: its value is written and the pipeline ends, or it is destroyed.
fn settle_promise(
    c: &mut Context<'_>,
    record: RootId,
    produced: RootId,
    then: RootId,
    destination: RootId,
    end: bool,
) -> Result<(), RootedError> {
    add_finishes(c, record, 1.0)?;
    let end_flag = c.boolean(end);
    let fulfilled = closure(
        c,
        crate::host::shared_vm::operation!("streamPipelineValue"),
        "",
        &[record, destination, end_flag],
    )?;
    let rejected = closure(
        c,
        crate::host::shared_vm::operation!("streamPipelineValueFailed"),
        "",
        &[record, destination],
    )?;
    c.call_rooted(then, produced, &[fulfilled, rejected])?;
    Ok(())
}

/// A web stream stage: the previous stage pumped into it (`pumpToWeb`).
fn web_stage(
    c: &mut Context<'_>,
    record: RootId,
    previous: RootId,
    stream: RootId,
    end: bool,
) -> Result<(), RootedError> {
    let input = if is_readable_node_stream(c, previous, false)? {
        async_iterable(c, previous)?
    } else if utils::is_readable_stream(c, previous)? || is_iterable(c, previous, None)? {
        previous
    } else if utils::is_transform_stream(c, previous)? {
        get(c, previous, "readable")?
    } else {
        let error = errors::invalid_argument_type(
            c,
            previous,
            "val",
            "an instance of Readable, Iterable, AsyncIterable, ReadableStream, or TransformStream",
        )?;
        return Err(c.throw(error));
    };
    add_finishes(c, record, 1.0)?;
    let finish = get(c, record, "finish")?;
    super::super::webstreams_shared_vm::adapters::pump_to_web(c, input, stream, finish, end)
}

fn node_stage(
    c: &mut Context<'_>,
    record: RootId,
    previous: RootId,
    stream: RootId,
    end: bool,
    last: bool,
) -> Result<(), RootedError> {
    let finish = get(c, record, "finish")?;
    let previous = if utils::is_transform_stream(c, previous)? && !is_node_stream(c, previous)? {
        get(c, previous, "readable")?
    } else {
        previous
    };
    if is_readable_node_stream(c, previous, false)? {
        add_finishes(c, record, PIPE_FINISHES)?;
        let cleanup = pipe(c, record, previous, stream, end)?;
        if last && utils::is_readable(c, stream)? == Some(true) {
            push_cleanup(c, record, cleanup)?;
        }
        return Ok(());
    }
    if is_iterable(c, previous, None)? {
        add_finishes(c, record, 1.0)?;
        return pump(c, previous, stream, finish, end);
    }
    let error = errors::invalid_argument_type(
        c,
        previous,
        "val",
        "an instance of Readable, Iterable, AsyncIterable, ReadableStream, or TransformStream",
    )?;
    Err(c.throw(error))
}
