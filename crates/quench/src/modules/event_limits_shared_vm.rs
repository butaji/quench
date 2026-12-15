//! Node's shared listener limit and its emitter/target projections.

use crate::host::shared_vm::marked_operation;
use crate::modules::event_target_shared_vm::{
    Accessor, AccessorName, Attr, Attrs, DataValue, FunctionName, Key, Member, Method, MethodData,
    install_members,
};
use crate::modules::js::{get, is_nullish, node_state, set};
use crate::modules::node_errors_shared_vm::{ErrorClass, throw_plain_coded};
use quench_runtime::{NativeContext, RootId, RootedError};

pub(crate) const DEFAULT_MAX_LISTENERS: f64 = 10.0;
// AbortSignal disables leak warnings by default, independently of emitter defaults.
pub(crate) const ABORT_SIGNAL_MAX_LISTENERS: f64 = 0.0;

// Keep strict JavaScript assignment errors in the runtime's property semantics.
fn assign(
    context: &mut NativeContext<'_>,
    data: RootId,
    object: RootId,
    key: RootId,
    value: RootId,
) -> Result<(), RootedError> {
    let operation = get(context, data, "assign")?;
    let undefined = context.undefined();
    context.call_rooted(operation, undefined, &[object, key, value])?;
    Ok(())
}
fn validate(context: &mut NativeContext<'_>, value: RootId, name: &str) -> Result<(), RootedError> {
    let Some(number) = context
        .rooted_value(value)
        .and_then(|value| value.as_number())
    else {
        return Err(super::util_shared_vm::argument_type_error(
            context, value, name, "number",
        )?);
    };
    if number.is_nan() || number < 0.0 {
        let received = super::util_shared_vm::range_error_received(context, value)?;
        return Err(throw_plain_coded(
            context,
            ErrorClass::RangeError,
            crate::modules::codes::OUT_OF_RANGE,
            &format!(
                "The value of \"{name}\" is out of range. It must be >= 0. Received {received}"
            ),
        ));
    }
    Ok(())
}

pub(crate) fn initialize(context: &mut NativeContext<'_>) -> Result<(), RootedError> {
    let state = node_state(context);
    let data = state
        .borrow()
        .apis
        .event_targets_api
        .ok_or_else(|| RootedError::host("event listener configuration missing"))?;
    let global = context.global_root()?;
    let emitter = get(context, global, "__nodeEventEmitter")?;
    let prototype = get(context, emitter, "prototype")?;
    define_max_listener_methods(context, data, emitter, prototype)?;
    define_default_max_listeners(context, data, emitter)?;
    let limits = [
        get(context, data, "maxKey")?,
        get(context, data, "warnedKey")?,
    ];
    install_members(
        context,
        emitter,
        &[
            Member::Data(Key::Name("kMaxEventTargetListeners"), DataValue::Capture(0)),
            Member::Data(
                Key::Name("kMaxEventTargetListenersWarned"),
                DataValue::Capture(1),
            ),
        ],
        Attrs::of(&[]),
        &limits,
    )?;
    Ok(())
}

/// The prototype's `getMaxListeners` and `setMaxListeners`, reading the shared limit.
const PROTOTYPE_MAX_LISTENER_METHODS: [Member; 2] = [
    Member::Method(Method::named(
        "getMaxListeners",
        marked_operation!("emitterProtoMaxGet"),
        MethodData::Capture(0),
    )),
    Member::Method(Method::named(
        "setMaxListeners",
        marked_operation!("emitterProtoMaxSet"),
        MethodData::Capture(0),
    )),
];

/// The emitter constructor's `getMaxListeners` and `setMaxListeners`, reading the shared limit.
const EMITTER_MAX_LISTENER_METHODS: [Member; 2] = [
    Member::Method(Method::named(
        "getMaxListeners",
        marked_operation!("eventsMaxGet"),
        MethodData::Capture(0),
    )),
    Member::Method(
        Method::named(
            "setMaxListeners",
            marked_operation!("eventsMaxSet"),
            MethodData::Capture(0),
        )
        .with_function_name(FunctionName::Empty),
    ),
];

/// Defines `getMaxListeners` and `setMaxListeners` on the EventEmitter prototype and on the
/// emitter constructor. Node's `EventEmitter.setMaxListeners` is an anonymous function assignment.
fn define_max_listener_methods(
    context: &mut NativeContext<'_>,
    data: RootId,
    emitter: RootId,
    prototype: RootId,
) -> Result<(), RootedError> {
    install_members(
        context,
        prototype,
        &PROTOTYPE_MAX_LISTENER_METHODS,
        Attrs::ENUMERABLE,
        &[data],
    )?;
    install_members(
        context,
        emitter,
        &EMITTER_MAX_LISTENER_METHODS,
        Attrs::ENUMERABLE,
        &[data],
    )
}

/// Defines the emitter's `defaultMaxListeners` accessor pair over the shared default.
fn define_default_max_listeners(
    context: &mut NativeContext<'_>,
    data: RootId,
    emitter: RootId,
) -> Result<(), RootedError> {
    let accessor = Member::Accessor(Accessor {
        key: Key::Name("defaultMaxListeners"),
        getter: marked_operation!("eventsDefaultMaxGet"),
        setter: Some(marked_operation!("eventsDefaultMaxSet")),
        getter_data: MethodData::Capture(0),
        setter_data: MethodData::Capture(0),
        naming: AccessorName::Bare,
    });
    install_members(
        context,
        emitter,
        &[accessor],
        Attrs::of(&[Attr::Enumerable]),
        &[data],
    )
}

pub(crate) fn default_get(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let data = context.host_function_data()?;
    get(context, data, "defaultMaxListeners")
}
pub(crate) fn default_set(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let undefined = context.undefined();
    let value = args.first().copied().unwrap_or(undefined);
    validate(context, value, "defaultMaxListeners")?;
    let data = context.host_function_data()?;
    set(context, data, "defaultMaxListeners", value)?;
    Ok(undefined)
}
fn emitter_max(
    context: &mut NativeContext<'_>,
    data: RootId,
    emitter: RootId,
) -> Result<RootId, RootedError> {
    let value = get(context, emitter, "_maxListeners")?;
    if context
        .rooted_value(value)
        .is_some_and(|value| value.is_undefined())
    {
        get(context, data, "defaultMaxListeners")
    } else {
        Ok(value)
    }
}
pub(crate) fn emitter_get(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let undefined = context.undefined();
    let target = args.first().copied().unwrap_or(undefined);
    let data = context.host_function_data()?;
    emitter_max(context, data, target)
}
pub(crate) fn emitter_set(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let undefined = context.undefined();
    let target = args.first().copied().unwrap_or(undefined);
    let value = args.get(1).copied().unwrap_or(undefined);
    validate(context, value, "setMaxListeners")?;
    let data = context.host_function_data()?;
    let key = context.string_rooted("_maxListeners");
    assign(context, data, target, key, value)?;
    Ok(target)
}
pub(crate) fn global_get(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let undefined = context.undefined();
    let target = args.first().copied().unwrap_or(undefined);
    let data = context.host_function_data()?;
    if !is_nullish(context, target) {
        let method = get(context, target, "getMaxListeners")?;
        if context.is_callable_rooted(method)? {
            return emitter_max(context, data, target);
        }
        let key = get(context, data, "maxKey")?;
        let maximum = context.get_property_rooted(target, key)?;
        if context
            .rooted_value(maximum)
            .is_some_and(|value| value.as_number().is_some())
        {
            return Ok(maximum);
        }
    }
    Err(super::util_shared_vm::argument_type_error(
        context,
        target,
        "emitter",
        "EventEmitter or EventTarget",
    )?)
}
pub(crate) fn global_set(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let undefined = context.undefined();
    let data = context.host_function_data()?;
    let mut maximum = args.first().copied().unwrap_or(undefined);
    if context
        .rooted_value(maximum)
        .is_some_and(|value| value.is_undefined())
    {
        maximum = get(context, data, "defaultMaxListeners")?;
    }
    validate(context, maximum, "setMaxListeners")?;
    if args.len() <= 1 {
        set(context, data, "defaultMaxListeners", maximum)?;
        return Ok(undefined);
    }
    for target in args[1..].iter().copied() {
        set_target_limit(context, data, target, maximum)?;
    }
    Ok(undefined)
}

fn set_target_limit(
    context: &mut NativeContext<'_>,
    data: RootId,
    target: RootId,
    maximum: RootId,
) -> Result<(), RootedError> {
    let undefined = context.undefined();
    let constructor = if is_nullish(context, target) {
        undefined
    } else {
        get(context, target, "constructor")?
    };
    let branded = if is_nullish(context, constructor) {
        false
    } else {
        let key = get(context, data, "brandKey")?;
        let brand = context.get_property_rooted(constructor, key)?;
        context.truthy_rooted(brand)?
    };
    if branded {
        let key = get(context, data, "maxKey")?;
        assign(context, data, target, key, maximum)?;
        let key = get(context, data, "warnedKey")?;
        let no = context.boolean(false);
        assign(context, data, target, key, no)?;
    } else {
        let method = get(context, target, "setMaxListeners")?;
        if !context.is_callable_rooted(method)? {
            return Err(super::util_shared_vm::argument_type_error(
                context,
                target,
                "eventTargets",
                "EventEmitter or EventTarget",
            )?);
        }
        let method = get(context, target, "setMaxListeners")?;
        context.call_rooted(method, target, &[maximum])?;
    }
    Ok(())
}

/// Derive warning metadata after the bridge installs the new listener array.
/// Warning state belongs to the canonical listener array.
pub(super) fn registered(
    context: &mut NativeContext<'_>,
    data: RootId,
    target: RootId,
    event: RootId,
    previous: RootId,
    current: RootId,
) -> Result<RootId, RootedError> {
    let undefined = context.undefined();
    if context
        .rooted_value(previous)
        .is_some_and(|value| value.is_undefined())
    {
        super::event_constructor_shared_vm::event_added(context, target)?;
    }
    if !context.is_array_rooted(current)? {
        return Ok(undefined);
    }
    let Some((limit, count)) = exceeded_limit(context, data, target, current)? else {
        return Ok(undefined);
    };
    let warned = get(context, current, "warned")?;
    if context.truthy_rooted(warned)? {
        return Ok(undefined);
    }
    let yes = context.boolean(true);
    set(context, current, "warned", yes)?;
    emit_leak_warning(context, data, target, event, limit, count)?;
    Ok(undefined)
}

/// The listener limit and the listener count, when the count exceeds a positive limit.
fn exceeded_limit(
    context: &mut NativeContext<'_>,
    data: RootId,
    target: RootId,
    current: RootId,
) -> Result<Option<(RootId, RootId)>, RootedError> {
    let limit = emitter_max(context, data, target)?;
    let limit_value = context
        .rooted_value(limit)
        .and_then(|value| value.as_number())
        .unwrap_or_default();
    let count = get(context, current, "length")?;
    let count_value = context
        .rooted_value(count)
        .and_then(|value| value.as_number())
        .unwrap_or_default();
    Ok((limit_value > 0.0 && count_value > limit_value).then_some((limit, count)))
}

fn emit_leak_warning(
    context: &mut NativeContext<'_>,
    data: RootId,
    target: RootId,
    event: RootId,
    limit: RootId,
    count: RootId,
) -> Result<(), RootedError> {
    let undefined = context.undefined();
    let utility = super::util_shared_vm::module(context)?;
    let inspect = super::util_shared_vm::internal_inspect(context)?;
    let options = context.null_object_rooted()?;
    let depth = context.number(-1.0);
    set(context, options, "depth", depth)?;
    let target_text = context.call_rooted(inspect, utility, &[target, options])?;
    let target_text = context.to_string(target_text)?;
    let string = get(context, data, "stringCtor")?;
    let event_text = context.call_rooted(string, undefined, &[event])?;
    let event_text = context.to_string(event_text)?;
    let limit_text = context.to_string(limit)?;
    let count_text = context.to_string(count)?;
    let warning = context.error_rooted(&format!(
        "Possible EventEmitter memory leak detected. {count_text} {event_text} listeners added to {target_text}. MaxListeners is {limit_text}. Use emitter.setMaxListeners() to increase limit"))?;
    let name = context.string_rooted("MaxListenersExceededWarning");
    set(context, warning, "name", name)?;
    set(context, warning, "emitter", target)?;
    set(context, warning, "type", event)?;
    set(context, warning, "count", count)?;
    let global = context.global_root()?;
    let process = get(context, global, "process")?;
    let emit_warning = get(context, process, "emitWarning")?;
    context.call_rooted(emit_warning, process, &[warning])?;
    Ok(())
}

/// `EventEmitter.prototype.getMaxListeners()`.
pub(crate) fn proto_max_get(
    context: &mut NativeContext<'_>,
    this: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let missing = context.undefined();
    emitter_get(context, missing, &[this])
}

/// `EventEmitter.prototype.setMaxListeners(n)`.
pub(crate) fn proto_max_set(
    context: &mut NativeContext<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let missing = context.undefined();
    let value = args.first().copied().unwrap_or(missing);
    emitter_set(context, missing, &[this, value])
}
