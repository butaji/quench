//! `timers/promises`: the promise-returning timers, abort wiring and the Scheduler API.

use super::options::{require_timeout_delay, retain_promise_options};
use super::*;
use crate::host::shared_vm::marked_operation;
use crate::modules::event_target_shared_vm::{
    Attrs, DataValue, Key, Member, Method, MethodData, install_members,
};
use crate::modules::js::{arg, is_undefined};
use crate::modules::node_errors_shared_vm::codes::Code;
use crate::modules::node_errors_shared_vm::plain_coded;
use crate::modules::node_errors_shared_vm::{ErrorClass, throw_plain_coded};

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
    install_members(
        context,
        module,
        &[Member::Data(Key::Name("scheduler"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[scheduler],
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
    let global = context.global_root()?;
    let proxy_key = context.string_rooted("Proxy");
    let proxy = context.get_property_rooted(global, proxy_key)?;
    let object_key = context.string_rooted("Object");
    let object = context.get_property_rooted(global, object_key)?;
    let handler = context.object_rooted()?;
    let illegal_constructor = context.host_function(crate::host::shared_vm::operation!(
        "timersPromiseSchedulerConstructor",
    ))?;
    install_members(
        context,
        handler,
        &[Member::Data(Key::Name("apply"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[illegal_constructor],
    )?;
    install_members(
        context,
        handler,
        &[Member::Data(Key::Name("construct"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[illegal_constructor],
    )?;
    let constructor = context.construct_rooted(proxy, proxy, &[object, handler])?;
    install_members(
        context,
        scheduler,
        &[Member::Data(
            Key::Name("constructor"),
            DataValue::Capture(0),
        )],
        Attrs::ENUMERABLE,
        &[constructor],
    )?;
    Ok(scheduler)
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
    install_members(
        context,
        operation,
        &[Member::Data(
            Key::Name(PROMISE_STATE),
            DataValue::Capture(0),
        )],
        Attrs::ENUMERABLE,
        &[state],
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
    install_members(
        context,
        operation,
        &[Member::Data(Key::Name(PROMISE_KIND), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[kind_value],
    )?;
    install_members(
        context,
        operation,
        &[Member::Data(
            Key::Name(PROMISE_DELAY),
            DataValue::Capture(0),
        )],
        Attrs::ENUMERABLE,
        &[delay],
    )?;
    install_members(
        context,
        operation,
        &[Member::Data(
            Key::Name(PROMISE_VALUE),
            DataValue::Capture(0),
        )],
        Attrs::ENUMERABLE,
        &[value],
    )?;
    install_members(
        context,
        operation,
        &[Member::Data(
            Key::Name(PROMISE_OPTIONS),
            DataValue::Capture(0),
        )],
        Attrs::ENUMERABLE,
        &[options],
    )?;
    let executor = context.host_function_with_data(
        crate::host::shared_vm::operation!("timersPromiseSchedule"),
        operation,
    )?;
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
    install_members(
        context,
        operation,
        &[Member::Data(
            Key::Name(PROMISE_RESOLVE),
            DataValue::Capture(0),
        )],
        Attrs::ENUMERABLE,
        &[resolve],
    )?;
    install_members(
        context,
        operation,
        &[Member::Data(
            Key::Name(PROMISE_REJECT),
            DataValue::Capture(0),
        )],
        Attrs::ENUMERABLE,
        &[reject],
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
        let error = abort_error(context, signal)?;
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
    let listener = context.host_function_with_data(
        crate::host::shared_vm::operation!("timersPromiseAbort"),
        operation,
    )?;
    install_members(
        context,
        operation,
        &[Member::Data(
            Key::Name(PROMISE_LISTENER),
            DataValue::Capture(0),
        )],
        Attrs::ENUMERABLE,
        &[listener],
    )?;
    let event_name = context.string_rooted("abort");
    let listener_options = context.object_rooted()?;
    let once = context.boolean(true);
    install_members(
        context,
        listener_options,
        &[Member::Data(Key::Name("once"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[once],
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
    let callback = context.host_function_with_data(
        crate::host::shared_vm::operation!("timersPromiseComplete"),
        operation,
    )?;
    let handle = if kind == PROMISE_IMMEDIATE {
        let receiver = context.undefined();
        set_immediate(context, receiver, &[callback])?
    } else {
        let delay = get(context, operation, PROMISE_DELAY)?;
        let referenced = get(context, operation, PROMISE_REFED)?;
        let referenced = context.truthy_rooted(referenced)?;
        schedule_timer(context, &[callback, delay], false, referenced)?
    };
    install_members(
        context,
        operation,
        &[Member::Data(
            Key::Name(PROMISE_HANDLE),
            DataValue::Capture(0),
        )],
        Attrs::ENUMERABLE,
        &[handle],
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
        let error = abort_error(context, signal)?;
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
        install_members(
            context,
            operation,
            &[Member::Data(
                Key::Name(PROMISE_STATE),
                DataValue::Capture(0),
            )],
            Attrs::ENUMERABLE,
            &[state],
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
        install_members(
            context,
            operation,
            &[Member::Data(
                Key::Name(PROMISE_STATE),
                DataValue::Capture(0),
            )],
            Attrs::ENUMERABLE,
            &[state],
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

pub(crate) fn abort_error(
    context: &mut NativeContext<'_>,
    signal: RootId,
) -> Result<RootId, RootedError> {
    let error = context.error_rooted("The operation was aborted")?;
    let name = context.string_rooted("AbortError");
    install_members(
        context,
        error,
        &[Member::Data(Key::Name("name"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[name],
    )?;
    let code = context.string_rooted("ABORT_ERR");
    install_members(
        context,
        error,
        &[Member::Data(Key::Name("code"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[code],
    )?;
    let cause = get(context, signal, "reason")?;
    if !is_undefined(context, cause) {
        install_members(
            context,
            error,
            &[Member::Data(Key::Name("cause"), DataValue::Capture(0))],
            Attrs::ENUMERABLE,
            &[cause],
        )?;
    }
    Ok(error)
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
