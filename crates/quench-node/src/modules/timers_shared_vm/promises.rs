//! `timers/promises`: the promise-returning timers, abort wiring and the Scheduler API.

use super::options::{require_timeout_delay, retain_promise_options};
use super::*;
use crate::host::shared_vm::marked_operation;
use crate::host::shared_vm::operation;
use crate::modules::event_target_shared_vm::{
    install_members, Attrs, DataValue, Key, Member, Method, MethodData,
};
use crate::modules::host_members::define_data;
use crate::modules::js::{arg, is_undefined};
use crate::modules::node_errors_shared_vm::codes::Code;
use crate::modules::node_errors_shared_vm::plain_coded;
use crate::modules::node_errors_shared_vm::{abort_error, AbortLayout, Cause, ABORTED};
use crate::modules::node_errors_shared_vm::{throw_plain_coded, ErrorClass};

pub(crate) fn promises_module(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    let module = context.object_rooted()?;
    let functions = [
        Member::Method(Method::named(
            "setTimeout",
            marked_operation!("timersPromiseSetTimeout"),
            MethodData::Plain,
        )),
        Member::Method(Method::named(
            "setImmediate",
            marked_operation!("timersPromiseSetImmediate"),
            MethodData::Plain,
        )),
        Member::Method(Method::named(
            "setInterval",
            marked_operation!("timersIntervalCreate"),
            MethodData::Plain,
        )),
    ];
    install_members(context, module, &functions, Attrs::ENUMERABLE, &[])?;
    let scheduler = scheduler_object(context)?;
    define_data(
        context,
        module,
        &[(Key::Name("scheduler"), scheduler)],
        Attrs::ENUMERABLE,
    )?;
    Ok(module)
}

fn scheduler_object(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    let scheduler = context.object_rooted()?;
    let wait = context.host_function_with_data(
        marked_operation!("timersPromiseSchedulerWait").id(),
        scheduler,
    )?;
    let yield_function = context.host_function_with_data(
        marked_operation!("timersPromiseSchedulerYield").id(),
        scheduler,
    )?;
    let functions = [
        Member::Data(Key::Name("wait"), DataValue::Capture(0)),
        Member::Data(Key::Name("yield"), DataValue::Capture(1)),
    ];
    install_members(
        context,
        scheduler,
        &functions,
        Attrs::ENUMERABLE,
        &[wait, yield_function],
    )?;
    define_scheduler_constructor(context, scheduler)?;
    Ok(scheduler)
}

/// The scheduler's `constructor`: a Proxy over `Object` whose traps refuse to construct.
fn define_scheduler_constructor(
    context: &mut NativeContext<'_>,
    scheduler: RootId,
) -> Result<(), RootedError> {
    let global = context.global_root()?;
    let proxy_key = context.string_rooted("Proxy");
    let proxy = context.get_property_rooted(global, proxy_key)?;
    let object_key = context.string_rooted("Object");
    let object = context.get_property_rooted(global, object_key)?;
    let handler = context.object_rooted()?;
    let illegal_constructor =
        context.host_function(operation!("timersPromiseSchedulerConstructor",))?;
    define_data(
        context,
        handler,
        &[(Key::Name("apply"), illegal_constructor)],
        Attrs::ENUMERABLE,
    )?;
    define_data(
        context,
        handler,
        &[(Key::Name("construct"), illegal_constructor)],
        Attrs::ENUMERABLE,
    )?;
    let constructor = context.construct_rooted(proxy, proxy, &[object, handler])?;
    define_data(
        context,
        scheduler,
        &[(Key::Name("constructor"), constructor)],
        Attrs::ENUMERABLE,
    )
}

pub(crate) fn promise_set_immediate(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let value = arg(context, args, 0);
    let options = arg(context, args, 1);
    promise_timer(context, PromiseTimerSpec::Immediate { value, options })
}

pub(crate) fn scheduler_wait(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let scheduler = context.host_function_data()?;
    if !context.same_value_rooted(receiver, scheduler)? {
        return invalid_scheduler_receiver(context);
    }
    let delay = arg(context, args, 0);
    let value = context.undefined();
    let options = arg(context, args, 1);
    promise_timer(
        context,
        PromiseTimerSpec::Timeout {
            delay,
            value,
            options,
        },
    )
}

pub(crate) fn scheduler_yield(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let scheduler = context.host_function_data()?;
    if !context.same_value_rooted(receiver, scheduler)? {
        return invalid_scheduler_receiver(context);
    }
    let value = context.undefined();
    let options = arg(context, args, 0);
    promise_timer(context, PromiseTimerSpec::Immediate { value, options })
}

pub(crate) fn scheduler_constructor(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    Err(throw_plain_coded(
        context,
        ErrorClass::TypeError,
        crate::modules::codes::ILLEGAL_CONSTRUCTOR,
        "Illegal constructor",
    ))
}

pub(super) enum PromiseTimerSpec {
    Timeout {
        delay: RootId,
        value: RootId,
        options: RootId,
    },
    Immediate {
        value: RootId,
        options: RootId,
    },
}

pub(super) fn promise_timer(
    context: &mut NativeContext<'_>,
    spec: PromiseTimerSpec,
) -> Result<RootId, RootedError> {
    let operation = context.object_rooted()?;
    let state = context.string_rooted(PROMISE_PENDING);
    define_data(
        context,
        operation,
        &[(Key::Name(PROMISE_STATE), state)],
        Attrs::ENUMERABLE,
    )?;
    let (kind, delay, value, options) = match spec {
        PromiseTimerSpec::Timeout {
            delay,
            value,
            options,
        } => (PROMISE_TIMEOUT, delay, value, options),
        PromiseTimerSpec::Immediate { value, options } => {
            let undefined = context.undefined();
            (PROMISE_IMMEDIATE, undefined, value, options)
        }
    };
    let kind_value = context.string_rooted(kind);
    for (name, slot) in [
        (PROMISE_KIND, kind_value),
        (PROMISE_DELAY, delay),
        (PROMISE_VALUE, value),
        (PROMISE_OPTIONS, options),
    ] {
        define_data(
            context,
            operation,
            &[(Key::Name(name), slot)],
            Attrs::ENUMERABLE,
        )?;
    }
    schedule_timer_promise(context, operation)
}

/// The promise a timer's `operation` settles: a `Promise` built by its executor, which schedules the timer.
fn schedule_timer_promise(
    context: &mut NativeContext<'_>,
    operation: RootId,
) -> Result<RootId, RootedError> {
    let executor =
        context.host_function_with_data(operation!("timersPromiseSchedule"), operation)?;
    let global = context.global_root()?;
    let promise_name = context.string_rooted("Promise");
    let promise_constructor = context.get_property_rooted(global, promise_name)?;
    context.construct_rooted(promise_constructor, promise_constructor, &[executor])
}

pub(crate) fn schedule_promise_timeout(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let operation = promise_executor_operation(context, args)?;
    let options = get(context, operation, PROMISE_OPTIONS)?;
    let kind = property_text(context, operation, PROMISE_KIND)?;
    if kind == PROMISE_TIMEOUT {
        require_timeout_delay(context, operation)?;
    }
    let signal = retain_promise_options(context, operation, options)?;
    if is_undefined(context, signal) {
        return schedule_promise_operation(context, operation);
    }
    listen_for_abort(context, operation, signal)
}

/// Installs the executor's `resolve` and `reject` on the operation's executor data.
fn promise_executor_operation(
    context: &mut NativeContext<'_>,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let Some(resolve) = args.first().copied() else {
        return Err(RootedError::host(
            "timers/promises Promise executor omitted resolve",
        ));
    };
    let reject = args
        .get(1)
        .copied()
        .ok_or_else(|| RootedError::host("timers/promises Promise executor omitted reject"))?;
    let operation = context.host_function_data()?;
    define_data(
        context,
        operation,
        &[(Key::Name(PROMISE_RESOLVE), resolve)],
        Attrs::ENUMERABLE,
    )?;
    define_data(
        context,
        operation,
        &[(Key::Name(PROMISE_REJECT), reject)],
        Attrs::ENUMERABLE,
    )?;
    Ok(operation)
}

/// Registers the abort listener on `signal`; rejects at once when the signal cannot be
/// listened to or has already aborted.
fn listen_for_abort(
    context: &mut NativeContext<'_>,
    operation: RootId,
    signal: RootId,
) -> Result<RootId, RootedError> {
    let add_listener = get(context, signal, "addEventListener")?;
    if !context.is_callable_rooted(add_listener)? {
        let error = type_error(
            context,
            "The signal option must be an AbortSignal",
            crate::modules::codes::INVALID_ARG_TYPE,
        )?;
        return reject_operation(context, operation, error);
    }
    if property_truthy(context, signal, "aborted")? {
        let error = abort_error(
            context,
            ABORTED,
            AbortLayout::NameCode,
            Some(Cause::EnumerableReason(signal)),
            None,
        )?;
        return reject_operation(context, operation, error);
    }
    attach_abort_listener(context, operation, signal, add_listener)?;
    schedule_promise_operation(context, operation)
}

fn attach_abort_listener(
    context: &mut NativeContext<'_>,
    operation: RootId,
    signal: RootId,
    add_listener: RootId,
) -> Result<(), RootedError> {
    let listener = context.host_function_with_data(operation!("timersPromiseAbort"), operation)?;
    define_data(
        context,
        operation,
        &[(Key::Name(PROMISE_LISTENER), listener)],
        Attrs::ENUMERABLE,
    )?;
    let event_name = context.string_rooted("abort");
    let listener_options = context.object_rooted()?;
    let once = context.boolean(true);
    define_data(
        context,
        listener_options,
        &[(Key::Name("once"), once)],
        Attrs::ENUMERABLE,
    )?;
    context.call_rooted(
        add_listener,
        signal,
        &[event_name, listener, listener_options],
    )?;
    Ok(())
}

fn schedule_promise_operation(
    context: &mut NativeContext<'_>,
    operation: RootId,
) -> Result<RootId, RootedError> {
    let kind = property_text(context, operation, PROMISE_KIND)?;
    let callback =
        context.host_function_with_data(operation!("timersPromiseComplete"), operation)?;
    let handle = if kind == PROMISE_IMMEDIATE {
        let receiver = context.undefined();
        set_immediate(context, receiver, &[callback])?
    } else {
        let delay = get(context, operation, PROMISE_DELAY)?;
        let referenced = get(context, operation, PROMISE_REFED)?;
        let referenced = context.truthy_rooted(referenced)?;
        schedule_timer(context, &[callback, delay], false, referenced)?
    };
    define_data(
        context,
        operation,
        &[(Key::Name(PROMISE_HANDLE), handle)],
        Attrs::ENUMERABLE,
    )?;
    let referenced = get(context, operation, PROMISE_REFED)?;
    if !context.truthy_rooted(referenced)? {
        if kind == PROMISE_IMMEDIATE {
            immediate_unref(context, handle, &[])?;
        } else {
            timer_unref(context, handle, &[])?;
        }
    }
    Ok(context.undefined())
}

pub(crate) fn complete_promise_operation(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    settle_operation(context)
}

pub(crate) fn abort_promise_operation(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let operation = context.host_function_data()?;
    if operation_pending(context, operation)? {
        let kind = property_text(context, operation, PROMISE_KIND)?;
        let handle = get(context, operation, PROMISE_HANDLE)?;
        if kind == PROMISE_IMMEDIATE {
            let receiver = context.undefined();
            clear_immediate(context, receiver, &[handle])?;
        } else {
            let receiver = context.undefined();
            clear_timer(context, receiver, &[handle])?;
        }
        let signal = get(context, operation, PROMISE_SIGNAL)?;
        let error = abort_error(
            context,
            ABORTED,
            AbortLayout::NameCode,
            Some(Cause::EnumerableReason(signal)),
            None,
        )?;
        reject_operation(context, operation, error)?;
    }
    Ok(context.undefined())
}

fn settle_operation(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    let operation = context.host_function_data()?;
    if operation_pending(context, operation)? {
        let signal = get(context, operation, PROMISE_SIGNAL)?;
        let listener = get(context, operation, PROMISE_LISTENER)?;
        remove_abort_listener(context, signal, listener)?;
        let state = context.string_rooted(PROMISE_FULFILLED);
        define_data(
            context,
            operation,
            &[(Key::Name(PROMISE_STATE), state)],
            Attrs::ENUMERABLE,
        )?;
        let resolve = get(context, operation, PROMISE_RESOLVE)?;
        let value = get(context, operation, PROMISE_VALUE)?;
        let receiver = context.undefined();
        context.call_rooted(resolve, receiver, &[value])?;
    }
    Ok(context.undefined())
}

fn reject_operation(
    context: &mut NativeContext<'_>,
    operation: RootId,
    error: RootId,
) -> Result<RootId, RootedError> {
    if operation_pending(context, operation)? {
        let signal = get(context, operation, PROMISE_SIGNAL)?;
        let listener = get(context, operation, PROMISE_LISTENER)?;
        remove_abort_listener(context, signal, listener)?;
        let state = context.string_rooted(PROMISE_REJECTED);
        define_data(
            context,
            operation,
            &[(Key::Name(PROMISE_STATE), state)],
            Attrs::ENUMERABLE,
        )?;
        let reject = get(context, operation, PROMISE_REJECT)?;
        let receiver = context.undefined();
        context.call_rooted(reject, receiver, &[error])?;
    }
    Ok(context.undefined())
}

fn remove_abort_listener(
    context: &mut NativeContext<'_>,
    signal: RootId,
    listener: RootId,
) -> Result<(), RootedError> {
    if is_undefined(context, signal) || is_undefined(context, listener) {
        return Ok(());
    }
    let remove = get(context, signal, "removeEventListener")?;
    if context.is_callable_rooted(remove)? {
        let event_name = context.string_rooted("abort");
        context.call_rooted(remove, signal, &[event_name, listener])?;
    }
    Ok(())
}

fn type_error(
    context: &mut NativeContext<'_>,
    message: &str,
    code: Code,
) -> Result<RootId, RootedError> {
    let error = plain_coded(context, ErrorClass::TypeError, code, message)?;
    Ok(error)
}

fn invalid_scheduler_receiver(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    let error = type_error(
        context,
        "Cannot read properties of an invalid Scheduler",
        crate::modules::codes::INVALID_THIS,
    )?;
    Err(context.throw(error))
}
