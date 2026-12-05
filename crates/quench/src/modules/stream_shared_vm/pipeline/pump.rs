//! `pumpToNode`'s lifecycle: the pump's record and the wait for drain, the resume and settle
//! callbacks, and the single finish that concludes the pump. The loop itself is in `iterate`.

use quench_runtime::{RootId, RootedError};

use super::iterate::next;
use crate::modules::js::{
    Context, Outcome, arg, call_method, captures, closure, get, is_nullish, put,
};
use crate::modules::stream_shared_vm::{
    Slot, attempt, await_then, eos, errors, intrinsic, on, put_bool,
};

/// `pumpToNode(iterable, writable, finish, { end })`.
pub(super) fn pump(
    c: &mut Context<'_>,
    iterable: RootId,
    writable: RootId,
    finish: RootId,
    end: bool,
) -> Result<(), RootedError> {
    let pump = pump_record(c, writable, finish, end)?;
    let intrinsics = intrinsic(c, |i| *i)?;
    let opened = attempt(open_iterator(
        c,
        pump,
        iterable,
        intrinsics.slot(Slot::AsyncIterator),
        intrinsics.slot(Slot::Iterator),
    ))?;
    if let Err(thrown) = opened {
        return fail(c, pump, thrown);
    }
    let need_drain = get(c, writable, "writableNeedDrain")?;
    if c.truthy_rooted(need_drain)? {
        return wait(
            c,
            pump,
            crate::host::shared_vm::operation!("streamPumpNext"),
        );
    }
    next(c, pump)
}

/// The pump's record: its writable, its finish, whether to end, its resume listener on
/// `drain`, and the end-of-stream cleanup of the writable.
fn pump_record(c: &mut Context<'_>, writable: RootId, finish: RootId, end: bool) -> Outcome {
    let pump = c.null_object_rooted()?;
    put(c, pump, "writable", writable)?;
    put(c, pump, "finish", finish)?;
    put_bool(c, pump, "end", end)?;
    let undefined = c.undefined();
    put(c, pump, "error", undefined)?;
    let resume = closure(
        c,
        crate::host::shared_vm::operation!("streamPumpResume"),
        "resume",
        &[pump],
    )?;
    put(c, pump, "resume", resume)?;
    on(c, writable, "drain", resume)?;
    let cleanup = eos::eos_with(c, writable, Some(false), None, resume)?;
    put(c, pump, "cleanup", cleanup)?;
    Ok(pump)
}

/// `for await (const chunk of iterable)`'s iterator: async, or a sync one whose values are
/// awaited.
fn open_iterator(
    c: &mut Context<'_>,
    pump: RootId,
    iterable: RootId,
    async_key: RootId,
    sync_key: RootId,
) -> Result<(), RootedError> {
    let method = c.get_property_rooted(iterable, async_key)?;
    let (method, synchronous) = if is_nullish(c, method) {
        (c.get_property_rooted(iterable, sync_key)?, true)
    } else {
        (method, false)
    };
    let iterator = c.call_rooted(method, iterable, &[])?;
    put(c, pump, "iterator", iterator)?;
    put_bool(c, pump, "sync", synchronous)
}

/// `await wait()`, then the continuation `operation`; a failure goes to the pump's catch.
pub(super) fn wait(
    c: &mut Context<'_>,
    pump: RootId,
    operation: quench_runtime::HostFunctionId,
) -> Result<(), RootedError> {
    let promise = c.pending_promise_rooted()?;
    let error = get(c, pump, "error")?;
    if c.truthy_rooted(error)? {
        c.reject_promise_rooted(promise, error)?;
    } else {
        put(c, pump, "waiting", promise)?;
    }
    let fulfilled = closure(c, operation, "", &[pump])?;
    let rejected = closure(
        c,
        crate::host::shared_vm::operation!("streamPumpBodyFailed"),
        "",
        &[pump],
    )?;
    await_then(c, promise, fulfilled, rejected)
}

/// `resume(err)`: record the error, release a waiting `wait()`.
pub(crate) fn pump_resume(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [pump] = captures(c)?;
    let error = arg(c, args, 0);
    if c.truthy_rooted(error)? {
        put(c, pump, "error", error)?;
    }
    let waiting = get(c, pump, "waiting")?;
    if !is_nullish(c, waiting) {
        let undefined = c.undefined();
        put(c, pump, "waiting", undefined)?;
        let error = get(c, pump, "error")?;
        if c.truthy_rooted(error)? {
            c.reject_promise_rooted(waiting, error)?;
        } else {
            c.resolve_promise_rooted(waiting, undefined)?;
        }
    }
    Ok(c.undefined())
}

pub(crate) fn pump_next(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let [pump] = captures(c)?;
    next(c, pump)?;
    Ok(c.undefined())
}

pub(crate) fn pump_closed(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let [pump, error] = captures(c)?;
    fail(c, pump, error)?;
    Ok(c.undefined())
}

pub(crate) fn pump_failed(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [pump] = captures(c)?;
    let error = arg(c, args, 0);
    fail(c, pump, error)?;
    Ok(c.undefined())
}

pub(crate) fn pump_ended(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let [pump] = captures(c)?;
    succeed(c, pump)?;
    Ok(c.undefined())
}

pub(super) fn succeed(c: &mut Context<'_>, pump: RootId) -> Result<(), RootedError> {
    let finish = get(c, pump, "finish")?;
    let undefined = c.undefined();
    c.call_rooted(finish, undefined, &[])?;
    conclude(c, pump)
}

/// The pump's catch: `finish(error !== err ? aggregateTwoErrors(error, err) : err)`.
pub(super) fn fail(c: &mut Context<'_>, pump: RootId, thrown: RootId) -> Result<(), RootedError> {
    let held = get(c, pump, "error")?;
    let error = if c.strict_equal_rooted(held, thrown)? {
        thrown
    } else {
        errors::aggregate_two(c, held, thrown)?
    };
    let finish = get(c, pump, "finish")?;
    let undefined = c.undefined();
    c.call_rooted(finish, undefined, &[error])?;
    conclude(c, pump)
}

/// The pump's finally.
fn conclude(c: &mut Context<'_>, pump: RootId) -> Result<(), RootedError> {
    let cleanup = get(c, pump, "cleanup")?;
    eos::run_cleanup(c, cleanup)?;
    let writable = get(c, pump, "writable")?;
    let resume = get(c, pump, "resume")?;
    let drain = c.string_rooted("drain");
    call_method(c, writable, "off", &[drain, resume]).map(drop)
}
