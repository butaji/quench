//! Async iteration over a ReadableStream: `values()`, the iterator `next` and `return` steps.

use super::*;
use crate::modules::event_target_shared_vm::{
    install_members, Attrs, DataValue, Key, Member as TableMember,
};

pub(super) fn values(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let stream = stream_of(c, this)?;
    let options = dictionary(c, args, 0, "options", Dictionary::ObjectsAndNull)?;
    let prevent_cancel = optional(c, options, "preventCancel")?;
    let prevent_cancel = c.truthy_rooted(prevent_cancel)?;
    let reader = default_reader(c, stream)?;
    let reader = slots(c, reader)?;
    let state = record(c, &[iteration::READER], &[reader])?;
    put_flag(c, state, iteration::DONE, false)?;
    put_flag(c, state, iteration::STARTED, false)?;
    put_flag(c, state, iteration::PREVENT_CANCEL, prevent_cancel)?;
    let iterator = c.object_rooted()?;
    for (name, member, length) in [
        ("next", Member::IteratorNext, 0),
        ("return", Member::IteratorReturn, 1),
    ] {
        let method = function(c, member, name, &[state])?;
        set_length(c, method, length)?;
        let key = c.string_rooted(name);
        install_members(
            c,
            iterator,
            &[TableMember::Data(Key::Rooted(key), DataValue::Capture(0))],
            Attrs::ENUMERABLE,
            &[method],
        )?;
    }
    let key = intrinsic(c, key::ASYNC_ITERATOR_KEY)?;
    let method = function(c, Member::IteratorSelf, "[Symbol.asyncIterator]", &[])?;
    install_members(
        c,
        iterator,
        &[TableMember::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[method],
    )?;
    let base = intrinsic(c, key::ASYNC_ITERATOR)?;
    c.set_prototype_rooted(iterator, base)?;
    Ok(iterator)
}

/// The iterator's queued steps: `current = current ? then(current, steps, steps) : steps()`.
pub(super) fn chain_step(
    c: &mut Context<'_>,
    state: RootId,
    step: Member,
    value: RootId,
) -> Outcome {
    let current = get(c, state, iteration::CURRENT)?;
    let next = if is_undefined(c, current) {
        run_iteration_step(c, state, step, value)?
    } else {
        upon(c, current, Some(step), Some(step), &[state, value])?
    };
    put(c, state, iteration::CURRENT, next)?;
    Ok(next)
}
fn run_iteration_step(c: &mut Context<'_>, state: RootId, step: Member, value: RootId) -> Outcome {
    match step {
        Member::IteratorNextSteps => next_steps(c, state),
        Member::Construct
        | Member::Locked
        | Member::Cancel
        | Member::GetReader
        | Member::PipeThrough
        | Member::PipeTo
        | Member::Tee
        | Member::Values
        | Member::From
        | Member::Inspect
        | Member::IsDisturbed
        | Member::IsErrored
        | Member::IsReadable
        | Member::ReaderConstruct
        | Member::ReaderRead
        | Member::ReaderReleaseLock
        | Member::ReaderClosed
        | Member::ReaderCancel
        | Member::ReaderInspect
        | Member::ControllerConstruct
        | Member::ControllerDesiredSize
        | Member::ControllerClose
        | Member::ControllerEnqueue
        | Member::ControllerError
        | Member::ControllerInspect
        | Member::ErrorFunction
        | Member::Nop
        | Member::StartFulfilled
        | Member::StartRejected
        | Member::PullFulfilled
        | Member::PullRejected
        | Member::Ignore
        | Member::IteratorNext
        | Member::IteratorReturn
        | Member::IteratorSelf
        | Member::IteratorReturnSteps
        | Member::IteratorReturnFulfilled
        | Member::IteratorReturnRejected
        | Member::TeePull
        | Member::TeeCancel1
        | Member::TeeCancel2
        | Member::TeeChunk
        | Member::TeeClose
        | Member::TeeReaderError
        | Member::FromPull
        | Member::FromPulled
        | Member::FromCancel
        | Member::FromCanceled
        | Member::FromSyncNext => return_steps(c, state, value),
    }
}

pub(super) fn next_steps(c: &mut Context<'_>, state: RootId) -> Outcome {
    if flag(c, state, iteration::DONE)? {
        let undefined = c.undefined();
        let result = done_result(c, undefined)?;
        return resolved(c, result);
    }
    let reader = get(c, state, iteration::READER)?;
    let stream = get(c, reader, STREAM)?;
    if is_undefined(c, stream) {
        return rejected_with(
            c,
            WebError::InvalidState("The reader is not bound to a ReadableStream"),
        );
    }
    let promise = deferred(c)?;
    let request = new_request(
        c,
        ReadSteps::Iterator,
        &[PROMISE, request::READER, request::ITERATION, KIND],
        &[promise, reader, state],
    )?;
    default_reader_read(c, reader, request)?;
    Ok(promise)
}

/// The iterator's `returnSteps(value)`, an async function.
pub(super) fn return_steps(c: &mut Context<'_>, state: RootId, value: RootId) -> Outcome {
    let promise = deferred(c)?;
    let finished = done_result(c, value)?;
    if flag(c, state, iteration::DONE)? {
        c.resolve_promise_rooted(promise, finished)?;
        return Ok(promise);
    }
    put_flag(c, state, iteration::DONE, true)?;
    let reader = get(c, state, iteration::READER)?;
    let stream = get(c, reader, STREAM)?;
    if is_undefined(c, stream) {
        let error = create_error(
            c,
            WebError::InvalidState("The reader is not bound to a ReadableStream"),
        )?;
        c.reject_promise_rooted(promise, error)?;
        return Ok(promise);
    }
    if !flag(c, state, iteration::PREVENT_CANCEL)? {
        let result = cancel(c, stream, value)?;
        generic_release(c, reader)?;
        // `await result; return { done: true, value }`.
        let awaited = resolved(c, result)?;
        upon(
            c,
            awaited,
            Some(Member::IteratorReturnFulfilled),
            Some(Member::IteratorReturnRejected),
            &[promise, finished],
        )?;
        return Ok(promise);
    }
    generic_release(c, reader)?;
    c.resolve_promise_rooted(promise, finished)?;
    Ok(promise)
}

/// An iterator read's close or error: the iteration is done and the reader released.
pub(super) fn finish_iteration(c: &mut Context<'_>, request: RootId) -> Done {
    let state = get(c, request, request::ITERATION)?;
    let undefined = c.undefined();
    put(c, state, iteration::CURRENT, undefined)?;
    put_flag(c, state, iteration::DONE, true)?;
    let reader = get(c, request, request::READER)?;
    generic_release(c, reader)
}
