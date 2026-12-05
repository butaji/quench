//! `Readable.prototype.pipe` and `unpipe`: the record of listeners a pipe installs on its
//! source and destination, its drain handling, and its cleanup.

use super::*;

const PIPE_LISTENERS: &[(&str, crate::host::shared_vm::MarkedOperation)] = &[
    (
        "onunpipe",
        crate::host::shared_vm::marked_operation!("streamPipeOnUnpipe"),
    ),
    (
        "onend",
        crate::host::shared_vm::marked_operation!("streamPipeOnEnd"),
    ),
    (
        "cleanup",
        crate::host::shared_vm::marked_operation!("streamPipeCleanup"),
    ),
    (
        "ondata",
        crate::host::shared_vm::marked_operation!("streamPipeOnData"),
    ),
    (
        "onerror",
        crate::host::shared_vm::marked_operation!("streamPipeOnError"),
    ),
    (
        "onclose",
        crate::host::shared_vm::marked_operation!("streamPipeOnClose"),
    ),
    (
        "onfinish",
        crate::host::shared_vm::marked_operation!("streamPipeOnFinish"),
    ),
    (
        "unpipe",
        crate::host::shared_vm::marked_operation!("streamPipeUnpipe"),
    ),
];

pub(crate) fn pipe(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let (dest, options) = (arg(c, args, 0), arg(c, args, 1));
    let state = state_of(c, this)?;
    let pipes = get(c, state, "pipes")?;
    if number(c, pipes, "length")? == 1.0 && !state::has(c, state, MULTI_AWAIT_DRAIN)? {
        start_multi_await_drain(c, state)?;
    }
    call_method(c, pipes, "push", &[dest])?;
    let ends = pipe_ends(c, options)?;
    let do_end = ends && !is_standard_output(c, dest)?;
    let record = pipe_record(c, this, dest, state)?;
    attach_pipe(c, this, dest, state, record, do_end)?;
    let need_drain = get(c, dest, "writableNeedDrain")?;
    let yes = c.boolean(true);
    if c.strict_equal_rooted(need_drain, yes)? {
        pipe_pause(c, record)?;
    } else if !state::has(c, state, FLOWING)? {
        call_method(c, this, "resume", &[])?;
    }
    Ok(dest)
}

/// The second pipe of a source: the single drain waiter moves into a set of waiters.
fn start_multi_await_drain(c: &mut Context<'_>, state: RootId) -> Result<(), RootedError> {
    change(c, state, MULTI_AWAIT_DRAIN, 0)?;
    let writer = get(c, state, "awaitDrainWriters")?;
    let initial = if c.truthy_rooted(writer)? {
        c.array_rooted(&[writer])?
    } else {
        c.array_rooted(&[])?
    };
    let set = new_set(c, initial)?;
    put(c, state, "awaitDrainWriters", set)?;
    Ok(())
}

/// `options.end !== false`: whether the pipe ends its destination when the source ends.
fn pipe_ends(c: &mut Context<'_>, options: RootId) -> Result<bool, RootedError> {
    if !c.truthy_rooted(options)? {
        return Ok(true);
    }
    let end = get(c, options, "end")?;
    let no = c.boolean(false);
    Ok(!c.strict_equal_rooted(end, no)?)
}

/// The record a pipe's listeners share: its source, destination, state and `cleanedUp` flag.
fn pipe_record(
    c: &mut Context<'_>,
    this: RootId,
    dest: RootId,
    state: RootId,
) -> Result<RootId, RootedError> {
    let record = c.null_object_rooted()?;
    put(c, record, "src", this)?;
    put(c, record, "dest", dest)?;
    put(c, record, "state", state)?;
    put_bool(c, record, "cleanedUp", false)?;
    for &(name, operation) in PIPE_LISTENERS {
        let listener = closure(c, operation.id(), name, &[record])?;
        put(c, record, name, listener)?;
    }
    Ok(record)
}

/// Installs the pipe's listeners: the source's `end` (or `unpipe`) and `data`, and the
/// destination's `unpipe`, `error`, `close`, `finish`; then announces `pipe` on the
/// destination.
fn attach_pipe(
    c: &mut Context<'_>,
    this: RootId,
    dest: RootId,
    state: RootId,
    record: RootId,
    do_end: bool,
) -> Result<(), RootedError> {
    let end_listener = get(c, record, if do_end { "onend" } else { "unpipe" })?;
    if state::has(c, state, END_EMITTED)? {
        next_tick(c, end_listener, &[])?;
    } else {
        once(c, this, "end", end_listener)?;
    }
    let listener = get(c, record, "onunpipe")?;
    on(c, dest, "unpipe", listener)?;
    let listener = get(c, record, "ondata")?;
    on(c, this, "data", listener)?;
    let listener = get(c, record, "onerror")?;
    let error = c.string_rooted("error");
    super::super::legacy::prepend_listener(c, dest, error, listener)?;
    let listener = get(c, record, "onclose")?;
    once(c, dest, "close", listener)?;
    let listener = get(c, record, "onfinish")?;
    once(c, dest, "finish", listener)?;
    emit(c, dest, "pipe", &[this])?;
    Ok(())
}

/// `dest === process.stdout || dest === process.stderr`.
fn is_standard_output(c: &mut Context<'_>, dest: RootId) -> Result<bool, RootedError> {
    let process = node_state(c).borrow().process_module;
    let Some(process) = process else {
        return Ok(false);
    };
    for name in ["stdout", "stderr"] {
        let output = get(c, process, name)?;
        if c.strict_equal_rooted(dest, output)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn new_set(c: &mut Context<'_>, values: RootId) -> Outcome {
    let global = c.global_root()?;
    let set = get(c, global, "Set")?;
    c.construct_rooted(set, set, &[values])
}

pub(crate) fn pipe_on_unpipe(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [record] = captures(c)?;
    let (readable, info) = (arg(c, args, 0), arg(c, args, 1));
    let src = get(c, record, "src")?;
    if c.strict_equal_rooted(readable, src)? && c.truthy_rooted(info)? {
        let unpiped = get(c, info, "hasUnpiped")?;
        let no = c.boolean(false);
        if c.strict_equal_rooted(unpiped, no)? {
            put_bool(c, info, "hasUnpiped", true)?;
            pipe_cleanup_now(c, record)?;
        }
    }
    Ok(c.undefined())
}

pub(crate) fn pipe_on_end(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let [record] = captures(c)?;
    let dest = get(c, record, "dest")?;
    call_method(c, dest, "end", &[])?;
    Ok(c.undefined())
}

pub(crate) fn pipe_cleanup(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let [record] = captures(c)?;
    pipe_cleanup_now(c, record)?;
    Ok(c.undefined())
}

fn pipe_cleanup_now(c: &mut Context<'_>, record: RootId) -> Result<(), RootedError> {
    let src = get(c, record, "src")?;
    let dest = get(c, record, "dest")?;
    let drain = get(c, record, "ondrain")?;
    for (event, name) in [("close", "onclose"), ("finish", "onfinish")] {
        let listener = get(c, record, name)?;
        remove_listener(c, dest, event, listener)?;
    }
    if c.truthy_rooted(drain)? {
        remove_listener(c, dest, "drain", drain)?;
    }
    for (event, name) in [("error", "onerror"), ("unpipe", "onunpipe")] {
        let listener = get(c, record, name)?;
        remove_listener(c, dest, event, listener)?;
    }
    for (event, name) in [("end", "onend"), ("end", "unpipe"), ("data", "ondata")] {
        let listener = get(c, record, name)?;
        remove_listener(c, src, event, listener)?;
    }
    put_bool(c, record, "cleanedUp", true)?;
    let state = get(c, record, "state")?;
    let writers = get(c, state, "awaitDrainWriters")?;
    if c.truthy_rooted(drain)? && c.truthy_rooted(writers)? {
        let writable_state = get(c, dest, "_writableState")?;
        let waiting = if c.truthy_rooted(writable_state)? {
            let need = get(c, writable_state, "needDrain")?;
            c.truthy_rooted(need)?
        } else {
            true
        };
        if waiting {
            let undefined = c.undefined();
            c.call_rooted(drain, undefined, &[])?;
        }
    }
    Ok(())
}

/// The pipe's `pause()`: wait for this destination's drain.
fn pipe_pause(c: &mut Context<'_>, record: RootId) -> Result<(), RootedError> {
    let src = get(c, record, "src")?;
    let dest = get(c, record, "dest")?;
    let state = get(c, record, "state")?;
    let cleaned = get(c, record, "cleanedUp")?;
    if !c.truthy_rooted(cleaned)? {
        let pipes = get(c, state, "pipes")?;
        let count = number(c, pipes, "length")?;
        let first = get(c, pipes, "0")?;
        if count == 1.0 && c.strict_equal_rooted(first, dest)? {
            put(c, state, "awaitDrainWriters", dest)?;
            change(c, state, 0, MULTI_AWAIT_DRAIN)?;
        } else if count > 1.0 {
            let includes = call_method(c, pipes, "includes", &[dest])?;
            if c.truthy_rooted(includes)? {
                let writers = get(c, state, "awaitDrainWriters")?;
                call_method(c, writers, "add", &[dest])?;
            }
        }
        call_method(c, src, "pause", &[])?;
    }
    let drain = get(c, record, "ondrain")?;
    if !c.truthy_rooted(drain)? {
        let drain = closure(
            c,
            crate::host::shared_vm::operation!("streamPipeOnDrain"),
            "pipeOnDrainFunctionResult",
            &[src, dest],
        )?;
        put(c, record, "ondrain", drain)?;
        on(c, dest, "drain", drain)?;
    }
    Ok(())
}

pub(crate) fn pipe_on_data(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [record] = captures(c)?;
    let chunk = arg(c, args, 0);
    let dest = get(c, record, "dest")?;
    let written = call_method(c, dest, "write", &[chunk])?;
    let no = c.boolean(false);
    if c.strict_equal_rooted(written, no)? {
        pipe_pause(c, record)?;
    }
    Ok(c.undefined())
}

pub(crate) fn pipe_on_error(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [record] = captures(c)?;
    let error = arg(c, args, 0);
    pipe_unpipe_now(c, record)?;
    let dest = get(c, record, "dest")?;
    let listener = get(c, record, "onerror")?;
    remove_listener(c, dest, "error", listener)?;
    if listener_count(c, dest, "error")? == 0.0 {
        let writable_state = get(c, dest, "_writableState")?;
        let half = if c.truthy_rooted(writable_state)? {
            writable_state
        } else {
            get(c, dest, "_readableState")?
        };
        let emitted = if c.truthy_rooted(half)? {
            let emitted = get(c, half, "errorEmitted")?;
            Some(c.truthy_rooted(emitted)?)
        } else {
            None
        };
        if emitted == Some(false) {
            error_or_destroy(c, dest, error, false)?;
        } else {
            emit(c, dest, "error", &[error])?;
        }
    }
    Ok(c.undefined())
}

pub(crate) fn pipe_on_close(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let [record] = captures(c)?;
    let dest = get(c, record, "dest")?;
    let listener = get(c, record, "onfinish")?;
    remove_listener(c, dest, "finish", listener)?;
    pipe_unpipe_now(c, record)?;
    Ok(c.undefined())
}

pub(crate) fn pipe_on_finish(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let [record] = captures(c)?;
    let dest = get(c, record, "dest")?;
    let listener = get(c, record, "onclose")?;
    remove_listener(c, dest, "close", listener)?;
    pipe_unpipe_now(c, record)?;
    Ok(c.undefined())
}

pub(crate) fn pipe_unpipe(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let [record] = captures(c)?;
    pipe_unpipe_now(c, record)?;
    Ok(c.undefined())
}

fn pipe_unpipe_now(c: &mut Context<'_>, record: RootId) -> Result<(), RootedError> {
    let src = get(c, record, "src")?;
    let dest = get(c, record, "dest")?;
    call_method(c, src, "unpipe", &[dest]).map(drop)
}

/// `pipeOnDrain(src, dest)`'s listener: resume once every waiting destination drained.
pub(crate) fn pipe_on_drain(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let [src, dest] = captures(c)?;
    let state = state_of(c, src)?;
    let writers = get(c, state, "awaitDrainWriters")?;
    if c.strict_equal_rooted(writers, dest)? {
        let null = c.null();
        put(c, state, "awaitDrainWriters", null)?;
    } else if state::has(c, state, MULTI_AWAIT_DRAIN)? {
        call_method(c, writers, "delete", &[dest])?;
    }
    let writers = get(c, state, "awaitDrainWriters")?;
    let drained = !c.truthy_rooted(writers)? || number(c, writers, "size")? == 0.0;
    if drained && state::has(c, state, DATA_LISTENING)? {
        call_method(c, src, "resume", &[])?;
    }
    Ok(c.undefined())
}

pub(crate) fn unpipe(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let dest = arg(c, args, 0);
    let state = state_of(c, this)?;
    let info = c.object_rooted()?;
    put_bool(c, info, "hasUnpiped", false)?;
    let pipes = get(c, state, "pipes")?;
    if number(c, pipes, "length")? == 0.0 {
        return Ok(this);
    }
    if !c.truthy_rooted(dest)? {
        let fresh = c.array_rooted(&[])?;
        put(c, state, "pipes", fresh)?;
        call_method(c, this, "pause", &[])?;
        for destination in c.array_like_values_rooted(pipes)? {
            let info = c.object_rooted()?;
            put_bool(c, info, "hasUnpiped", false)?;
            emit(c, destination, "unpipe", &[this, info])?;
        }
        return Ok(this);
    }
    let index = call_method(c, pipes, "indexOf", &[dest])?;
    let index_value = c.to_number(index)?;
    if index_value < 0.0 {
        return Ok(this);
    }
    let one = c.number(1.0);
    call_method(c, pipes, "splice", &[index, one])?;
    if number(c, pipes, "length")? == 0.0 {
        call_method(c, this, "pause", &[])?;
    }
    emit(c, dest, "unpipe", &[this, info])?;
    Ok(this)
}
