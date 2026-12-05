//! `ReadSteps` and the read requests: how a request completes when a chunk, a close or an error reaches it.

use super::*;

/// How a read request completes: the reader whose `read` queued it, or an algorithm
/// reading on its own behalf.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReadSteps {
    /// `DefaultReadRequest`: settles `promise` with `{ value, done }`.
    Default,
    /// `ReadIntoRequest`: as `Default`, but a close carries the view it filled.
    Into,
    /// An async iterator's read.
    Iterator,
    /// A `pipeTo` read.
    Pipe,
    /// A default tee's read.
    Tee,
    /// A byte tee's default read.
    ByteTee,
    /// A byte tee's BYOB read.
    ByteTeeInto,
    /// A host consumer's read: `chunk`, `close` and `error` are its functions.
    Hook,
}

impl ReadSteps {
    const ALL: [Self; 8] = [
        Self::Default,
        Self::Into,
        Self::Iterator,
        Self::Pipe,
        Self::Tee,
        Self::ByteTee,
        Self::ByteTeeInto,
        Self::Hook,
    ];
}

pub(crate) fn new_request(
    c: &mut Context<'_>,
    steps: ReadSteps,
    names: &'static [&'static str],
    values: &[RootId],
) -> Outcome {
    let kind = c.number(steps as usize as f64);
    record(
        c,
        names,
        &values.iter().copied().chain([kind]).collect::<Vec<_>>(),
    )
}

pub(crate) fn steps_kind(c: &mut Context<'_>, request: RootId) -> Result<ReadSteps, RootedError> {
    let kind = num(c, request, KIND)? as usize;
    Ok(ReadSteps::ALL[kind])
}

/// A read request's chunk steps.
pub(crate) fn chunk_steps(c: &mut Context<'_>, request: RootId, chunk: RootId) -> Done {
    match steps_kind(c, request)? {
        ReadSteps::Default | ReadSteps::Into => {
            let promise = get(c, request, PROMISE)?;
            let result = read_result(c, chunk, false)?;
            settle(c, promise, result)
        }
        ReadSteps::Iterator => {
            let iteration = get(c, request, request::ITERATION)?;
            let undefined = c.undefined();
            put(c, iteration, iteration::CURRENT, undefined)?;
            let promise = get(c, request, PROMISE)?;
            let result = read_result(c, chunk, false)?;
            settle(c, promise, result)
        }
        ReadSteps::Pipe => pipe::read_chunk(c, request, chunk),
        ReadSteps::Tee => {
            let tee = get(c, request, request::TEE)?;
            let task = function(c, Member::TeeChunk, "", &[tee, chunk])?;
            c.queue_microtask_rooted(task, &[])
        }
        ReadSteps::ByteTee | ReadSteps::ByteTeeInto => byte::tee_chunk(c, request, chunk),
        ReadSteps::Hook => hook(c, request, request::CHUNK, chunk),
    }
}

/// A read request's close steps; `value` is the view a BYOB read filled, if any.
pub(crate) fn close_steps(c: &mut Context<'_>, request: RootId, value: RootId) -> Done {
    match steps_kind(c, request)? {
        ReadSteps::Default => {
            let promise = get(c, request, PROMISE)?;
            let undefined = c.undefined();
            let result = read_result(c, undefined, true)?;
            settle(c, promise, result)
        }
        ReadSteps::Into => {
            let promise = get(c, request, PROMISE)?;
            let result = read_result(c, value, true)?;
            settle(c, promise, result)
        }
        ReadSteps::Iterator => {
            finish_iteration(c, request)?;
            let promise = get(c, request, PROMISE)?;
            let undefined = c.undefined();
            let result = done_result(c, undefined)?;
            settle(c, promise, result)
        }
        ReadSteps::Pipe => {
            let promise = get(c, request, PROMISE)?;
            let done = c.boolean(true);
            settle(c, promise, done)
        }
        ReadSteps::Tee => {
            let tee = get(c, request, request::TEE)?;
            let task = function(c, Member::TeeClose, "", &[tee])?;
            let undefined = c.undefined();
            crate::modules::shared_event_loop::queue_next_tick(c, task, undefined, &[])
        }
        ReadSteps::ByteTee | ReadSteps::ByteTeeInto => byte::tee_close(c, request, value),
        ReadSteps::Hook => hook(c, request, request::CLOSE, value),
    }
}

/// A read request's error steps.
pub(crate) fn error_steps(c: &mut Context<'_>, request: RootId, error: RootId) -> Done {
    match steps_kind(c, request)? {
        ReadSteps::Default | ReadSteps::Into | ReadSteps::Pipe => {
            let promise = get(c, request, PROMISE)?;
            fail(c, promise, error)
        }
        ReadSteps::Iterator => {
            finish_iteration(c, request)?;
            let promise = get(c, request, PROMISE)?;
            fail(c, promise, error)
        }
        ReadSteps::Tee => {
            let tee = get(c, request, request::TEE)?;
            put_flag(c, tee, tee::READING, false)
        }
        ReadSteps::ByteTee | ReadSteps::ByteTeeInto => {
            let tee = get(c, request, request::TEE)?;
            put_flag(c, tee, tee::READING, false)
        }
        ReadSteps::Hook => hook(c, request, request::ERROR, error),
    }
}

fn hook(c: &mut Context<'_>, request: RootId, member: &str, value: RootId) -> Done {
    let function = get(c, request, member)?;
    let undefined = c.undefined();
    c.call_rooted(function, undefined, &[value]).map(drop)
}
