//! The `question` methods: the callback form and the promise form.

use crate::modules::node_errors_shared_vm::{ABORTED, AbortLayout, Cause, abort_error};
use super::slot::Slot;
use super::{call_slot, is_function, text};
use crate::modules::js::{
    Context, Outcome, arg, call_method, captures, closure, first_args, get, put_slot,
};
use crate::modules::stream_shared_vm::{put_bool, truthy_member};
use quench_runtime::{RootId, RootedError};

/// `readline.Interface.prototype.question(query[, options], cb)`.
pub(crate) fn question(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let [query, options, callback] = first_args(c, args);
    let mut callback = if is_function(c, options) {
        options
    } else {
        callback
    };
    let options = if c.is_object_rooted(options)? && !is_function(c, options) {
        Some(options)
    } else {
        None
    };
    if let Some(options) = options {
        let signal = get(c, options, "signal")?;
        if c.truthy_rooted(signal)? {
            let Some(answer) = abortable_answer(c, this, signal, callback)? else {
                return Ok(c.undefined());
            };
            callback = answer;
        }
    }
    if is_function(c, callback) {
        call_slot(c, this, Slot::Question, &[query, callback])?;
    }
    Ok(c.undefined())
}

/// The answer of a question a signal can cancel: aborting stops listening and cancels the
/// question; `None` when the signal has already aborted.
fn abortable_answer(
    c: &mut Context<'_>,
    this: RootId,
    signal: RootId,
    callback: RootId,
) -> Result<Option<RootId>, RootedError> {
    crate::modules::util_shared_vm::validate_abort_signal(c, signal, "options.signal")?;
    if truthy_member(c, signal, "aborted")? {
        return Ok(None);
    }
    let cancel = closure(
        c,
        crate::host::shared_vm::operation!("readlineQuestionAbort"),
        "onAbort",
        &[this],
    )?;
    listen_for_abort(c, signal, cancel)?;
    let answered = closure(
        c,
        crate::host::shared_vm::operation!("readlineQuestionAnswered"),
        "",
        &[signal, cancel, callback],
    )?;
    Ok(Some(answered))
}

/// Calls `listener` once, when `signal` aborts.
fn listen_for_abort(
    c: &mut Context<'_>,
    signal: RootId,
    listener: RootId,
) -> Result<(), RootedError> {
    let listen = c.object_rooted()?;
    put_bool(c, listen, "once", true)?;
    let abort = text(c, "abort");
    call_method(c, signal, "addEventListener", &[abort, listener, listen])?;
    Ok(())
}

pub(crate) fn question_abort(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let [interface] = captures(c)?;
    call_slot(c, interface, Slot::QuestionCancel, &[])?;
    Ok(c.undefined())
}

/// The answer callback of a question with a signal: stop listening, then answer.
pub(crate) fn question_answered(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [signal, listener, callback] = captures(c)?;
    let abort = text(c, "abort");
    call_method(c, signal, "removeEventListener", &[abort, listener])?;
    if is_function(c, callback) {
        let answer = arg(c, args, 0);
        let undefined = c.undefined();
        c.call_rooted(callback, undefined, &[answer])?;
    }
    Ok(c.undefined())
}

/// `question[util.promisify.custom](query, options)` and `readlinePromises.Interface.prototype.question`.
pub(crate) fn question_promise(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let (query, options) = (arg(c, args, 0), arg(c, args, 1));
    let signal = if c.is_object_rooted(options)? {
        get(c, options, "signal")?
    } else {
        c.undefined()
    };
    let promise = c.pending_promise_rooted()?;
    if c.truthy_rooted(signal)? {
        crate::modules::util_shared_vm::validate_abort_signal(c, signal, "options.signal")?;
        if truthy_member(c, signal, "aborted")? {
            let error = abort_error(c, ABORTED, AbortLayout::CauseFirst, Some(Cause::Reason(signal)), None)?;
            c.reject_promise_rooted(promise, error)?;
            return Ok(promise);
        }
    }
    let resolve = closure(
        c,
        crate::host::shared_vm::operation!("readlineQuestionResolve"),
        "",
        &[promise],
    )?;
    let reject = closure(
        c,
        crate::host::shared_vm::operation!("readlineQuestionReject"),
        "",
        &[promise],
    )?;
    put_slot(c, this, Slot::QuestionReject, reject)?;
    let answer = if c.truthy_rooted(signal)? {
        signal_answer(c, this, promise, signal, resolve)?
    } else {
        resolve
    };
    call_slot(c, this, Slot::Question, &[query, answer])?;
    Ok(promise)
}

/// The answer of a promised question a signal can cancel: aborting rejects the promise,
/// answering resolves it.
fn signal_answer(
    c: &mut Context<'_>,
    this: RootId,
    promise: RootId,
    signal: RootId,
    resolve: RootId,
) -> Outcome {
    let cancel = closure(
        c,
        crate::host::shared_vm::operation!("readlineQuestionAbortReject"),
        "onAbort",
        &[this, promise, signal],
    )?;
    listen_for_abort(c, signal, cancel)?;
    closure(
        c,
        crate::host::shared_vm::operation!("readlineQuestionAnswered"),
        "",
        &[signal, cancel, resolve],
    )
}

pub(crate) fn question_resolve(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [promise] = captures(c)?;
    let answer = arg(c, args, 0);
    c.resolve_promise_rooted(promise, answer)?;
    Ok(c.undefined())
}

pub(crate) fn question_reject(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [promise] = captures(c)?;
    let error = arg(c, args, 0);
    c.reject_promise_rooted(promise, error)?;
    Ok(c.undefined())
}

pub(crate) fn question_abort_reject(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let [interface, promise, signal] = captures(c)?;
    call_slot(c, interface, Slot::QuestionCancel, &[])?;
    let error = abort_error(c, ABORTED, AbortLayout::CauseFirst, Some(Cause::Reason(signal)), None)?;
    c.reject_promise_rooted(promise, error)?;
    Ok(c.undefined())
}
