//! Traced calls: `traceSync`, `tracePromise` and `traceCallback` publish their events around the call.

use super::*;

/// `traceCallback`'s `context`: the third argument.
const CALLBACK_CONTEXT_ARGUMENT: usize = 2;
/// `traceCallback`'s `thisArg`: the fourth argument.
const CALLBACK_THIS_ARGUMENT: usize = 3;
/// Where `traceCallback` forwards its own arguments.
const CALLBACK_FORWARDED_ARGUMENTS: usize = 4;

/// A traced callback's wrapper and its continuation's call.
const WRAPPED_CALLBACK: [&str; 2] = ["frame", "callback"];

const CALLBACK_CALL: [&str; 4] = ["frame", "callback", "receiver", "arguments"];

/// `traceCallback`'s default callback position: the last argument.
const LAST_ARGUMENT: f64 = -1.0;

/// A traced call's frame: `fn`, `thisArg`, the arguments, the context object (a new one for
/// undefined) and the receiver's event channels.
fn trace_frame(
    c: &mut Context<'_>,
    receiver: RootId,
    function: RootId,
    context: RootId,
    this: RootId,
    rest: &[RootId],
) -> Outcome {
    let context = if is_undefined(c, context) {
        c.object_rooted()?
    } else {
        context
    };
    let rest = c.array_rooted(rest)?;
    let mut fields = vec![function, this, rest, context];
    for &event in TRACE_EVENTS {
        fields.push(get(c, receiver, event)?);
    }
    c.record_rooted(false, &TRACE_FRAME, &fields)
}

/// Whether the tracing channel has a subscriber, read as Node reads `this.hasSubscribers`.
fn traced(c: &mut Context<'_>, receiver: RootId) -> Result<bool, RootedError> {
    let subscribed = get(c, receiver, "hasSubscribers")?;
    c.truthy_rooted(subscribed)
}

fn publish_event(c: &mut Context<'_>, frame: RootId, event: &str) -> Result<(), RootedError> {
    let channel = get(c, frame, event)?;
    let context = get(c, frame, "context")?;
    call_method(c, channel, "publish", &[context])?;
    Ok(())
}

/// `start.runStores(context, body)` for a traced call whose body is `op`.
fn run_traced(c: &mut Context<'_>, frame: RootId, op: quench_runtime::HostFunctionId) -> Outcome {
    let body = c.host_function_named_with_data(op, "", frame)?;
    let start = get(c, frame, "start")?;
    let context = get(c, frame, "context")?;
    call_method(c, start, "runStores", &[context, body])
}

/// `try { call } catch (err) { context.error = err; error.publish(context); throw err }
/// finally { end.publish(context) }`.
fn guarded(
    c: &mut Context<'_>,
    frame: RootId,
    call: impl FnOnce(&mut Context<'_>) -> Outcome,
) -> Outcome {
    let outcome = match call(c) {
        Err(RootedError {
            exception: Some(exception),
            error,
        }) => {
            let reported = report_error(c, frame, exception);
            reported.and(Err(RootedError {
                exception: Some(exception),
                error,
            }))
        }
        Err(uncatchable) => return Err(uncatchable),
        outcome => outcome,
    };
    publish_event(c, frame, "end")?;
    outcome
}

/// `context.error = error; error.publish(context)`.
fn report_error(c: &mut Context<'_>, frame: RootId, error: RootId) -> Result<(), RootedError> {
    let context = get(c, frame, "context")?;
    put(c, context, "error", error)?;
    publish_event(c, frame, "error")
}

/// The frame's call: `ReflectApply(fn, thisArg, args)`.
fn apply_frame(c: &mut Context<'_>, frame: RootId) -> Outcome {
    let function = get(c, frame, "function")?;
    let this = get(c, frame, "receiver")?;
    let rest = get(c, frame, "arguments")?;
    let rest = c.array_like_values_rooted(rest)?;
    c.call_rooted(function, this, &rest)
}

/// `traceSync(fn, context = {}, thisArg, ...args)`.
pub(crate) fn trace_sync(c: &mut Context<'_>, receiver: RootId, args: &[RootId]) -> Outcome {
    let function = arg(c, args, 0);
    let this = arg(c, args, THIS_ARGUMENT);
    let rest = args.get(FORWARDED_ARGUMENTS..).unwrap_or_default();
    if !traced(c, receiver)? {
        return c.call_rooted(function, this, rest);
    }
    let context = arg(c, args, 1);
    let frame = trace_frame(c, receiver, function, context, this, rest)?;
    run_traced(
        c,
        frame,
        crate::host::shared_vm::operation!("diagnosticsTraceSyncBody"),
    )
}

/// `traceSync`'s body: the call, its result stored as `context.result`.
pub(crate) fn trace_sync_body(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let frame = c.host_function_data()?;
    guarded(c, frame, |c| {
        let result = apply_frame(c, frame)?;
        let context = get(c, frame, "context")?;
        put(c, context, "result", result)?;
        Ok(result)
    })
}

/// `tracePromise(fn, context = {}, thisArg, ...args)`.
pub(crate) fn trace_promise(c: &mut Context<'_>, receiver: RootId, args: &[RootId]) -> Outcome {
    let function = arg(c, args, 0);
    let this = arg(c, args, THIS_ARGUMENT);
    let rest = args.get(FORWARDED_ARGUMENTS..).unwrap_or_default();
    if !traced(c, receiver)? {
        return c.call_rooted(function, this, rest);
    }
    let context = arg(c, args, 1);
    let frame = trace_frame(c, receiver, function, context, this, rest)?;
    run_traced(
        c,
        frame,
        crate::host::shared_vm::operation!("diagnosticsTracePromiseBody"),
    )
}

/// `tracePromise`'s body: the call's result as a native promise, settled through the
/// asynchronous events.
pub(crate) fn trace_promise_body(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let frame = c.host_function_data()?;
    guarded(c, frame, |c| {
        let mut promise = apply_frame(c, frame)?;
        let constructor = api_member(c, api::PROMISE)?;
        if !c.instance_of_rooted(promise, constructor)? {
            let resolve = api_member(c, api::PROMISE_RESOLVE)?;
            promise = c.call_rooted(resolve, constructor, &[promise])?;
        }
        let fulfilled = c.host_function_named_with_data(
            crate::host::shared_vm::operation!("diagnosticsTraceResolve"),
            "resolve",
            frame,
        )?;
        let rejected = c.host_function_named_with_data(
            crate::host::shared_vm::operation!("diagnosticsTraceReject"),
            "reject",
            frame,
        )?;
        let then = api_member(c, api::PROMISE_THEN)?;
        c.call_rooted(then, promise, &[fulfilled, rejected])
    })
}

fn publish_async_events(c: &mut Context<'_>, frame: RootId) -> Result<(), RootedError> {
    publish_event(c, frame, "asyncStart")?;
    publish_event(c, frame, "asyncEnd")
}

/// A traced promise's fulfilment: `context.result`, then the asynchronous events.
pub(crate) fn trace_resolve(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let frame = c.host_function_data()?;
    let result = arg(c, args, 0);
    let context = get(c, frame, "context")?;
    put(c, context, "result", result)?;
    publish_async_events(c, frame)?;
    Ok(result)
}

/// A traced promise's rejection: the error event, the asynchronous events, and a promise
/// rejected with the same reason.
pub(crate) fn trace_reject(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let frame = c.host_function_data()?;
    let reason = arg(c, args, 0);
    report_error(c, frame, reason)?;
    publish_async_events(c, frame)?;
    let constructor = api_member(c, api::PROMISE)?;
    let reject = api_member(c, api::PROMISE_REJECT)?;
    c.call_rooted(reject, constructor, &[reason])
}

/// `traceCallback(fn, position = -1, context = {}, thisArg, ...args)`: the callback at
/// `position` (from the end when negative) is replaced by one publishing the asynchronous
/// events around it.
pub(crate) fn trace_callback(c: &mut Context<'_>, receiver: RootId, args: &[RootId]) -> Outcome {
    let function = arg(c, args, 0);
    let this = arg(c, args, CALLBACK_THIS_ARGUMENT);
    let rest = args.get(CALLBACK_FORWARDED_ARGUMENTS..).unwrap_or_default();
    if !traced(c, receiver)? {
        return c.call_rooted(function, this, rest);
    }
    let position = arg(c, args, 1);
    let index = callback_index(c, position, rest.len())?;
    let callback = match index {
        Some(index) => rest[index],
        None => c.undefined(),
    };
    if !c.is_callable_rooted(callback)? {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            c, callback, "callback", "function",
        )?);
    }
    let index = index.expect("a callable callback is an argument");
    let context = arg(c, args, CALLBACK_CONTEXT_ARGUMENT);
    let mut rest = rest.to_vec();
    let frame = trace_frame(c, receiver, function, context, this, &[])?;
    let wrapper_data = c.record_rooted(false, &WRAPPED_CALLBACK, &[frame, callback])?;
    rest[index] = c.host_function_named_with_data(
        crate::host::shared_vm::operation!("diagnosticsTraceWrappedCallback"),
        "wrappedCallback",
        wrapper_data,
    )?;
    let rest = c.array_rooted(&rest)?;
    put(c, frame, "arguments", rest)?;
    run_traced(
        c,
        frame,
        crate::host::shared_vm::operation!("diagnosticsTraceCallbackBody"),
    )
}

/// The index among `length` arguments of the callback `position` names: negative positions
/// count from the end, and one out of range names none.
fn callback_index(
    c: &mut Context<'_>,
    position: RootId,
    length: usize,
) -> Result<Option<usize>, RootedError> {
    let position = if is_undefined(c, position) {
        LAST_ARGUMENT
    } else {
        c.to_number(position)?
    };
    let position = if position.is_nan() {
        0.0
    } else {
        position.trunc()
    };
    let index = if position < 0.0 {
        length as f64 + position
    } else {
        position
    };
    Ok((index >= 0.0 && index < length as f64).then_some(index as usize))
}

/// `traceCallback`'s body: the call, with the wrapped callback.
pub(crate) fn trace_callback_body(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let frame = c.host_function_data()?;
    guarded(c, frame, |c| apply_frame(c, frame))
}

/// `wrappedCallback(err, res)`: the error event or `context.result`, then the callback inside
/// `asyncStart.runStores`, `asyncEnd` published however it completes.
pub(crate) fn trace_wrapped_callback(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Outcome {
    let data = c.host_function_data()?;
    let frame = get(c, data, "frame")?;
    let callback = get(c, data, "callback")?;
    let error = arg(c, args, 0);
    if c.truthy_rooted(error)? {
        report_error(c, frame, error)?;
    } else {
        let result = arg(c, args, 1);
        let context = get(c, frame, "context")?;
        put(c, context, "result", result)?;
    }
    let arguments = c.array_rooted(args)?;
    let call = c.record_rooted(
        false,
        &CALLBACK_CALL,
        &[frame, callback, receiver, arguments],
    )?;
    let body = c.host_function_named_with_data(
        crate::host::shared_vm::operation!("diagnosticsTraceCallbackContinue"),
        "",
        call,
    )?;
    let async_start = get(c, frame, "asyncStart")?;
    let context = get(c, frame, "context")?;
    call_method(c, async_start, "runStores", &[context, body])?;
    Ok(c.undefined())
}

/// The traced callback's own call, `asyncEnd` published however it completes.
pub(crate) fn trace_callback_continue(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let call = c.host_function_data()?;
    let callback = get(c, call, "callback")?;
    let this = get(c, call, "receiver")?;
    let arguments = get(c, call, "arguments")?;
    let arguments = c.array_like_values_rooted(arguments)?;
    let outcome = c.call_rooted(callback, this, &arguments);
    let frame = get(c, call, "frame")?;
    publish_event(c, frame, "asyncEnd")?;
    outcome
}
