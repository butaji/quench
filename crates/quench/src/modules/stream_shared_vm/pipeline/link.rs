//! A pipe between two stages: `source.pipe(destination)`, the end and close bookkeeping that
//! goes with it, and the destination's and source's end-of-stream callbacks.

use quench_runtime::{RootId, RootedError};

use super::complete::finish_impl;
use crate::modules::js::{arg, call_method, captures, closure, get, put, Context, Outcome};
use crate::modules::stream_shared_vm::errors::{self, StreamError};
use crate::modules::stream_shared_vm::{eos, next_tick, on, once, put_bool, utils};

/// A `pipe()` link to a Node readable counts two finishes: its source and its destination.
pub(super) const PIPE_FINISHES: f64 = 2.0;

/// `pipe(src, dst, finish, finishOnlyHandleError, { end })`: the destination's cleanup.
pub(super) fn pipe(
    c: &mut Context<'_>,
    record: RootId,
    source: RootId,
    destination: RootId,
    end: bool,
) -> Outcome {
    let link = link_record(c, record, source, destination)?;
    let options = c.object_rooted()?;
    put_bool(c, options, "end", false)?;
    call_method(c, source, "pipe", &[destination, options])?;
    let finish = get(c, record, "finish")?;
    if end {
        end_with_source(c, link, source)?;
    } else {
        let undefined = c.undefined();
        c.call_rooted(finish, undefined, &[])?;
    }
    let source_done = closure(
        c,
        crate::host::shared_vm::operation!("streamPipelineSourceDone"),
        "",
        &[link],
    )?;
    eos::eos_with(c, source, Some(true), Some(false), source_done)?;
    eos::eos_with(c, destination, Some(false), Some(true), finish)
}

/// The pipe's link: the record, its two ends, whether the destination ended, and the
/// destination's `close` listener.
fn link_record(
    c: &mut Context<'_>,
    record: RootId,
    source: RootId,
    destination: RootId,
) -> Outcome {
    let link = c.null_object_rooted()?;
    put(c, link, "record", record)?;
    put(c, link, "source", source)?;
    put(c, link, "destination", destination)?;
    put_bool(c, link, "ended", false)?;
    let closed = closure(
        c,
        crate::host::shared_vm::operation!("streamPipelineDestinationClosed"),
        "",
        &[link],
    )?;
    on(c, destination, "close", closed)?;
    Ok(link)
}

/// Ends the destination once the source ends: at once when it already has, else on `end`.
fn end_with_source(c: &mut Context<'_>, link: RootId, source: RootId) -> Result<(), RootedError> {
    let end_destination = closure(
        c,
        crate::host::shared_vm::operation!("streamPipelineEndDestination"),
        "endFn",
        &[link],
    )?;
    if utils::is_readable_finished(c, source, None)? == Some(true) {
        next_tick(c, end_destination, &[])?;
    } else {
        once(c, source, "end", end_destination)?;
    }
    Ok(())
}

pub(crate) fn destination_closed(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let [link] = captures(c)?;
    let ended = get(c, link, "ended")?;
    if !c.truthy_rooted(ended)? {
        let record = get(c, link, "record")?;
        let error = errors::create(c, StreamError::PrematureClose)?;
        finish_impl(c, record, error, false)?;
    }
    Ok(c.undefined())
}

pub(crate) fn end_destination(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let [link] = captures(c)?;
    put_bool(c, link, "ended", true)?;
    let destination = get(c, link, "destination")?;
    call_method(c, destination, "end", &[])?;
    Ok(c.undefined())
}

/// The source's end of stream: a premature close of a source that ended cleanly waits for
/// its `end`.
pub(crate) fn source_done(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [link] = captures(c)?;
    let error = arg(c, args, 0);
    let record = get(c, link, "record")?;
    let source = get(c, link, "source")?;
    let finish = get(c, record, "finish")?;
    let state = get(c, source, "_readableState")?;
    let wait_for_end = c.truthy_rooted(error)?
        && errors::has_code(
            c,
            error,
            crate::modules::codes::STREAM_PREMATURE_CLOSE.as_str(),
        )?
        && c.truthy_rooted(state)?
        && {
            let ended = get(c, state, "ended")?;
            let errored = get(c, state, "errored")?;
            let emitted = get(c, state, "errorEmitted")?;
            c.truthy_rooted(ended)? && !c.truthy_rooted(errored)? && !c.truthy_rooted(emitted)?
        };
    if wait_for_end {
        once(c, source, "end", finish)?;
        once(c, source, "error", finish)?;
    } else {
        let undefined = c.undefined();
        c.call_rooted(finish, undefined, &[error])?;
    }
    Ok(c.undefined())
}
