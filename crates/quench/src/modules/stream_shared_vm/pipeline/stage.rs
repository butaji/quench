//! A pipeline stage's callbacks: its `destroy` registration and end-of-stream cleanup, the
//! error listener a Node stream carries, and the settlement of a function stage's promise.

use quench_runtime::RootId;

use crate::modules::js::{
    Context, Outcome, arg, call_method, captures, closure, get, is_nullish, put,
};
use crate::modules::stream_shared_vm::errors::{self, StreamError};
use crate::modules::stream_shared_vm::{destroy, eos, next_tick, on, put_bool, remove_listener};

/// `destroyer(stream, reading, writing)`: registers the stage's `destroy` and returns its
/// end-of-stream cleanup.
pub(super) fn destroyer(
    c: &mut Context<'_>,
    record: RootId,
    stream: RootId,
    reading: bool,
    writing: bool,
) -> Outcome {
    let stage = c.null_object_rooted()?;
    put(c, stage, "stream", stream)?;
    put_bool(c, stage, "finished", false)?;
    let closed = closure(
        c,
        crate::host::shared_vm::operation!("streamPipelineStageClosed"),
        "",
        &[stage],
    )?;
    on(c, stream, "close", closed)?;
    let settled = closure(
        c,
        crate::host::shared_vm::operation!("streamPipelineStageSettled"),
        "",
        &[stage],
    )?;
    let cleanup = eos::eos_with(c, stream, Some(reading), Some(writing), settled)?;
    let destroy = closure(
        c,
        crate::host::shared_vm::operation!("streamPipelineStageDestroy"),
        "destroy",
        &[stage],
    )?;
    let destroys = get(c, record, "destroys")?;
    call_method(c, destroys, "push", &[destroy])?;
    Ok(cleanup)
}

pub(crate) fn stage_closed(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let [stage] = captures(c)?;
    put_bool(c, stage, "finished", true)?;
    Ok(c.undefined())
}

pub(crate) fn stage_settled(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [stage] = captures(c)?;
    let error = arg(c, args, 0);
    let clean = !c.truthy_rooted(error)?;
    put_bool(c, stage, "finished", clean)?;
    Ok(c.undefined())
}

pub(crate) fn stage_destroy(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [stage] = captures(c)?;
    let finished = get(c, stage, "finished")?;
    if c.truthy_rooted(finished)? {
        return Ok(c.undefined());
    }
    put_bool(c, stage, "finished", true)?;
    let stream = get(c, stage, "stream")?;
    let error = arg(c, args, 0);
    let error = if c.truthy_rooted(error)? {
        error
    } else {
        errors::create(c, StreamError::Destroyed("pipe"))?
    };
    destroy::destroyer(c, stream, error)?;
    Ok(c.undefined())
}

pub(crate) fn remove_error_listener(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let [stream, listener] = captures(c)?;
    remove_listener(c, stream, "error", listener)?;
    Ok(c.undefined())
}

/// A final function stage's promise fulfilled: write its value and end.
pub(crate) fn value(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [record, destination, end] = captures(c)?;
    let value = arg(c, args, 0);
    put(c, record, "value", value)?;
    if !is_nullish(c, value) {
        call_method(c, destination, "write", &[value])?;
    }
    if c.truthy_rooted(end)? {
        call_method(c, destination, "end", &[])?;
    }
    let finish = get(c, record, "finish")?;
    next_tick(c, finish, &[])?;
    Ok(c.undefined())
}

pub(crate) fn value_failed(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [record, destination] = captures(c)?;
    let error = arg(c, args, 0);
    call_method(c, destination, "destroy", &[error])?;
    let finish = get(c, record, "finish")?;
    next_tick(c, finish, &[error])?;
    Ok(c.undefined())
}
