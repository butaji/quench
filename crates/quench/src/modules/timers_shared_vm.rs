//! Shared timers, immediates and `timers/promises` for the shared VM.
use crate::modules::js::{THIRD_ARGUMENT, arg, get, node_state};
use crate::modules::node_errors_shared_vm::{throw_plain_coded, Plain};
use crate::modules::shared_event_loop::SharedCallback;
use quench_runtime::{NativeContext, RootId, RootedError};

#[path = "timers_shared_vm/handles.rs"]
mod handles;
#[path = "timers_shared_vm/immediates.rs"]
mod immediates;
#[path = "timers_shared_vm/invocation.rs"]
mod invocation;
#[path = "timers_shared_vm/options.rs"]
mod options;
#[path = "timers_shared_vm/promises.rs"]
mod promises;
#[path = "timers_shared_vm/schedule.rs"]
mod schedule;

use handles::{bind_handle, timer_id, HandleKind};
pub(crate) use handles::{
    active_resources, clear_timer, handle_has_ref, immediate_dispose, immediate_ref,
    immediate_unref, prune, settle_guest_immediate, timer_close, timer_dispose, timer_handle_api,
    timer_ref, timer_unref, HandleRefs,
};
pub(crate) use immediates::{clear_immediate, set_immediate};
pub(crate) use invocation::{invoke_timeout, refresh, repeat_delay};
pub(crate) use promises::{
    abort_error, abort_promise_operation, complete_promise_operation, promise_set_immediate,
    promises_module, schedule_promise_timeout, scheduler_constructor, scheduler_wait,
    scheduler_yield,
};
use promises::{promise_timer, PromiseTimerSpec};
pub(super) use schedule::schedule_timer;
pub(crate) use schedule::{set_interval, set_timeout, TimerDurationWarnings};

pub(crate) const TIMER_DESTROYED: &str = "_destroyed";
pub(crate) const TIMER_REPEAT: &str = "_repeat";
const TIMER_CALLBACK: &str = "_onTimeout";
const TIMER_ARGS: &str = "_timerArgs";
const TIMER_DELAY: &str = "_idleTimeout";
const TIMER_ID: &str = "\0quench:shared-timer-id";
const IMMEDIATE_ID: &str = "\0quench:shared-immediate-id";
const PROMISE_STATE: &str = "\0quench:timer-promise-state";
const PROMISE_KIND: &str = "\0quench:timer-promise-kind";
const PROMISE_DELAY: &str = "\0quench:timer-promise-delay";
const PROMISE_VALUE: &str = "\0quench:timer-promise-value";
const PROMISE_REFED: &str = "\0quench:timer-promise-refed";
const PROMISE_OPTIONS: &str = "\0quench:timer-promise-options";
const PROMISE_RESOLVE: &str = "\0quench:timer-promise-resolve";
const PROMISE_REJECT: &str = "\0quench:timer-promise-reject";
const PROMISE_SIGNAL: &str = "\0quench:timer-promise-signal";
const PROMISE_LISTENER: &str = "\0quench:timer-promise-listener";
const PROMISE_HANDLE: &str = "\0quench:timer-promise-handle";
const PROMISE_PENDING: &str = "pending";
const PROMISE_FULFILLED: &str = "fulfilled";
const PROMISE_REJECTED: &str = "rejected";
const PROMISE_TIMEOUT: &str = "timeout";
const PROMISE_IMMEDIATE: &str = "immediate";
const DEFAULT_TIMER_DELAY_MS: u64 = 1;
pub(crate) const MAX_TIMER_DELAY_MS: u64 = 2_147_483_647;
const CALLBACK_TIMER_EXPORTS: &[&str] = &[
    "setTimeout",
    "clearTimeout",
    "setInterval",
    "clearInterval",
    "setImmediate",
    "clearImmediate",
];

#[derive(Clone, Copy)]
pub(crate) struct TimerHandleApi {
    pub(crate) async_id_key: RootId,
    pub(crate) primitive_key: RootId,
    pub(crate) primitive_registry: RootId,
    pub(crate) primitive_cleanup: RootId,
    pub(crate) delete_property: RootId,
    pub(crate) number_string: RootId,
    pub(crate) timer_callback: RootId,
    pub(crate) repeat_delay: RootId,
    pub(crate) apply: RootId,
    pub(crate) binding: RootId,
    pub(crate) timeout_prototype: RootId,
    pub(crate) immediate_prototype: RootId,
}

pub(crate) fn queue_microtask(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let Some(callback) = args.first().copied() else {
        return invalid_callback(context, "undefined");
    };
    if !context.is_callable_rooted(callback)? {
        return invalid_callback(context, "non-function");
    }
    context.queue_microtask_rooted(callback, &[])?;
    Ok(context.undefined())
}

pub(crate) fn timers_module(
    context: &mut NativeContext<'_>,
    promises: RootId,
) -> Result<RootId, RootedError> {
    let module = context.object_rooted()?;
    let global = context.global_root()?;
    for name in CALLBACK_TIMER_EXPORTS {
        let key = context.string_rooted(name);
        let function = context.get_property_rooted(global, key)?;
        if !context.set_property_rooted(module, key, function, module)? {
            return Err(RootedError::host(format!("cannot install timers.{name}")));
        }
    }
    let promises_key = context.string_rooted("promises");
    if !context.set_property_rooted(module, promises_key, promises, module)? {
        return Err(RootedError::host("cannot install timers.promises"));
    }
    Ok(module)
}

fn invalid_callback(
    context: &mut NativeContext<'_>,
    received: &str,
) -> Result<RootId, RootedError> {
    Err(throw_plain_coded(
        context,
        Plain::TypeError,
        crate::modules::codes::INVALID_ARG_TYPE,
        &format!("The \"callback\" argument must be of type function. Received {received}"),
    ))
}

fn install(
    context: &mut NativeContext<'_>,
    object: RootId,
    name: &str,
    value: RootId,
) -> Result<(), RootedError> {
    let key = context.string_rooted(name);
    if context.set_property_rooted(object, key, value, object)? {
        Ok(())
    } else {
        Err(RootedError::host(format!("cannot install {name}")))
    }
}

fn property_truthy(
    context: &mut NativeContext<'_>,
    object: RootId,
    name: &str,
) -> Result<bool, RootedError> {
    let value = get(context, object, name)?;
    context.truthy_rooted(value)
}

fn property_text(
    context: &mut NativeContext<'_>,
    object: RootId,
    name: &str,
) -> Result<String, RootedError> {
    let value = get(context, object, name)?;
    context
        .string_text(value)?
        .ok_or_else(|| RootedError::host(format!("{name} is not a string")))
}

fn operation_pending(
    context: &mut NativeContext<'_>,
    operation: RootId,
) -> Result<bool, RootedError> {
    Ok(property_text(context, operation, PROMISE_STATE)? == PROMISE_PENDING)
}

fn release_callback(
    context: &mut NativeContext<'_>,
    callback: SharedCallback,
) -> Result<(), RootedError> {
    let completed = if let Some(execution) = callback.execution {
        let result =
            crate::modules::async_hooks_shared_vm::complete_callback_context(context, execution.id);
        context.release_root(execution.resource);
        result
    } else {
        Ok(())
    };
    context.release_root(callback.callback);
    context.release_root(callback.receiver);
    for argument in callback.args {
        context.release_root(argument);
    }
    completed
}

pub(crate) fn install_promisify_globals(
    context: &mut NativeContext<'_>,
) -> Result<(), RootedError> {
    let global = context.global_root()?;
    let symbol = get(context, global, "Symbol")?;
    let registry = get(context, symbol, "for")?;
    let name = context.string_rooted("nodejs.util.promisify.custom");
    let custom = context.call_rooted(registry, symbol, &[name])?;
    for name in ["setTimeout", "setImmediate"] {
        let function = get(context, global, name)?;
        let name = context.string_rooted(name);
        let getter = context.host_function_with_data(
            crate::host::shared_vm::operation!("timerPromisifyGet"),
            name,
        )?;
        let key = context.string_rooted("name");
        let value = context.string_rooted("get");
        context.define_data_property_rooted(getter, key, value, false, false, true)?;
        let descriptor = context.null_object_rooted()?;
        install(context, descriptor, "get", getter)?;
        let yes = context.boolean(true);
        install(context, descriptor, "enumerable", yes)?;
        context.define_property_descriptor_rooted(function, custom, descriptor)?;
    }
    Ok(())
}

pub(crate) fn promisify_get(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let name = context.host_function_data()?;
    let module = crate::host::shared_vm::commonjs::timers_promises_module(context)?;
    context.get_property_rooted(module, name)
}

/// Node registers the original receiver only on its first primitive conversion.
pub(crate) fn to_primitive(
    context: &mut NativeContext<'_>,
    handle: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let api = timer_handle_api(context)?;
    let id = context.get_property_rooted(handle, api.async_id_key)?;
    let known = context.get_property_rooted(handle, api.primitive_key)?;
    if !context.truthy_rooted(known)? {
        let yes = context.boolean(true);
        if !context.set_property_rooted(handle, api.primitive_key, yes, handle)? {
            let error = context
                .type_error_rooted("Cannot assign to read only timer primitive registration")?;
            return Err(context.throw(error));
        }
        context.set_property_rooted(api.primitive_registry, id, handle, api.primitive_registry)?;
    }
    Ok(id)
}

/// Remove the primitive alias at real cancellation/completion. A firing timer
/// supplies the identity read before its callback, matching Node's snapshot.
pub(crate) fn primitive_cleanup(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let handle = args[0];
    let api = timer_handle_api(context)?;
    let known = context.get_property_rooted(handle, api.primitive_key)?;
    if context.truthy_rooted(known)? {
        let id = match args.get(1).copied() {
            Some(id) => id,
            None => context.get_property_rooted(handle, api.async_id_key)?,
        };
        let undefined = context.undefined();
        context.call_rooted(
            api.delete_property,
            undefined,
            &[api.primitive_registry, id],
        )?;
    }
    Ok(context.undefined())
}

pub(crate) fn promise_set_timeout(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let delay = arg(context, args, 0);
    let value = arg(context, args, 1);
    let options = arg(context, args, THIRD_ARGUMENT);
    promise_timer(
        context,
        PromiseTimerSpec::Timeout {
            delay,
            value,
            options,
        },
    )
}

/// `setTimeout(callback, delay)`: the positional arguments that schedule a timer, before `options`.
const SCHEDULE_ARGUMENTS: usize = 2;

pub(crate) fn set_unref_timeout(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    schedule_timer(context, &args[..args.len().min(SCHEDULE_ARGUMENTS)], false, false)
}

pub(crate) fn internal_module(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    let module = context.object_rooted()?;
    let method = context.host_function_named(
        crate::host::shared_vm::operation!("internalSetUnrefTimeout"),
        "setUnrefTimeout",
    )?;
    install(context, module, "setUnrefTimeout", method)?;
    let maximum = context.number(MAX_TIMER_DELAY_MS as f64);
    install(context, module, "TIMEOUT_MAX", maximum)?;
    Ok(module)
}

/// The shared host's logical-process monotonic origin owns this clock;
/// mutable public process.uptime and guest wall clocks do not replace it.
pub(crate) fn libuv_now(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let milliseconds = node_state(context).borrow().process_control.uptime()
        * quench_runtime::units::MILLISECONDS_PER_SECOND;
    Ok(context.number(milliseconds.floor()))
}

pub(crate) fn binding(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    Ok(timer_handle_api(context)?.binding)
}

quench_runtime::snap_struct!(TimerHandleApi {
    async_id_key,
    primitive_key,
    primitive_registry,
    primitive_cleanup,
    delete_property,
    number_string,
    timer_callback,
    repeat_delay,
    apply,
    binding,
    timeout_prototype,
    immediate_prototype,
});
