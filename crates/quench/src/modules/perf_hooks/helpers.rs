//! `perf_hooks`' shared helpers: the group's shared data, private-slot and receiver checks,
//! the errors, the class, method and getter definers, and the monotonic clock.
use super::*;

/// The group's shared data, building the module on first use.
pub(in crate::modules) fn shared_api(c: &mut Context<'_>) -> Outcome {
    let api = node_state(c).borrow().native.performance.api;
    if let Some(api) = api {
        return Ok(api);
    }
    crate::host::shared_vm::commonjs::perf_hooks_module(c)?;
    node_state(c)
        .borrow()
        .native
        .performance
        .api
        .ok_or_else(|| RootedError::host("perf_hooks data missing"))
}

pub(in crate::modules) fn api_member(c: &mut Context<'_>, name: &str) -> Outcome {
    let api = shared_api(c)?;
    get(c, api, name)
}

/// The private slot `slot` of `object`, when it carries one.
pub(in crate::modules) fn slot(
    c: &mut Context<'_>,
    object: RootId,
    slot: &str,
) -> Result<Option<RootId>, RootedError> {
    if !c.is_object_rooted(object)? && !c.is_callable_rooted(object)? {
        return Ok(None);
    }
    let key = api_member(c, slot)?;
    let value = c.get_property_rooted(object, key)?;
    Ok((!is_undefined(c, value)).then_some(value))
}

pub(in crate::modules) fn attach_slot(
    c: &mut Context<'_>,
    object: RootId,
    slot: &str,
    value: RootId,
) -> Result<(), RootedError> {
    let key = api_member(c, slot)?;
    c.define_data_property_rooted(object, key, value, true, false, true)?;
    Ok(())
}

/// The slot `slot` of the receiver, or `ERR_INVALID_THIS` naming `class`.
pub(in crate::modules) fn receiver_slot(
    c: &mut Context<'_>,
    receiver: RootId,
    slot_name: &str,
    class: &str,
) -> Outcome {
    match slot(c, receiver, slot_name)? {
        Some(value) => Ok(value),
        None => Err(invalid_this(c, class)),
    }
}

pub(in crate::modules) fn invalid_this(c: &mut Context<'_>, class: &str) -> RootedError {
    crate::modules::event_target_shared_vm::invalid_this(
        c,
        &format!("Value of \"this\" must be of type {class}"),
    )
}

pub(in crate::modules) fn illegal_constructor(c: &mut Context<'_>) -> RootedError {
    throw_coded(
        c,
        ErrorClass::TypeError,
        crate::modules::codes::ILLEGAL_CONSTRUCTOR,
        "Illegal constructor",
    )
}

/// `ERR_OUT_OF_RANGE`: `The value of "<name>" is out of range. It must be <requirement>.`
pub(in crate::modules) fn out_of_range(
    c: &mut Context<'_>,
    name: &str,
    requirement: &str,
    value: RootId,
) -> RootedError {
    let received = match crate::modules::util_shared_vm::range_error_received(c, value) {
        Ok(received) => received,
        Err(error) => return error,
    };
    let message = format!(
        "The value of \"{name}\" is out of range. It must be {requirement}. Received {received}"
    );
    throw_coded(
        c,
        ErrorClass::RangeError,
        crate::modules::codes::OUT_OF_RANGE,
        &message,
    )
}

pub(in crate::modules) fn type_error_arg(
    c: &mut Context<'_>,
    value: RootId,
    name: &str,
    expected: &str,
) -> RootedError {
    match crate::modules::util_shared_vm::argument_type_error(c, value, name, expected) {
        Ok(error) | Err(error) => error,
    }
}

/// `validateObject(value, name)`: an object, not null, an array or a function.
pub(in crate::modules) fn validate_object(
    c: &mut Context<'_>,
    value: RootId,
    name: &str,
) -> Result<(), RootedError> {
    if c.is_object_rooted(value)?
        && !is_nullish(c, value)
        && !c.is_array_rooted(value)?
        && !c.is_callable_rooted(value)?
    {
        return Ok(());
    }
    Err(type_error_arg(c, value, name, "Object"))
}

/// `${value}`, a symbol throwing.
pub(in crate::modules) fn to_text(
    c: &mut Context<'_>,
    value: RootId,
) -> Result<String, RootedError> {
    let text = crate::modules::event_target_shared_vm::to_dom_string(c, value)?;
    c.to_string(text)
}

pub(in crate::modules) fn number_of(c: &Context<'_>, value: RootId) -> Option<f64> {
    c.rooted_value(value).and_then(|value| value.as_number())
}

pub(in crate::modules) fn define_methods(
    c: &mut Context<'_>,
    holder: RootId,
    methods: &[Method],
    enumerable: bool,
) -> Result<(), RootedError> {
    for &(name, op, length) in methods {
        let function = c.host_function_named(op.id(), name)?;
        let length = c.number(length);
        c.define_named_data_property_rooted(function, "length", length, false, false, true)?;
        c.define_named_data_property_rooted(holder, name, function, true, enumerable, true)?;
    }
    Ok(())
}

pub(in crate::modules) fn define_getter(
    c: &mut Context<'_>,
    holder: RootId,
    name: &str,
    op: crate::host::shared_vm::MarkedOperation,
    data: RootId,
    enumerable: bool,
) -> Result<(), RootedError> {
    let getter = c.host_function_named_with_data(op.id(), &format!("get {name}"), data)?;
    let key = c.string_rooted(name);
    let undefined = c.undefined();
    let fields = DescriptorFields {
        get: Some(getter),
        set: Some(undefined),
        enumerable: Some(enumerable),
        configurable: Some(true),
        ..DescriptorFields::default()
    };
    c.define_property_fields_rooted(holder, key, fields)?;
    Ok(())
}

/// `[util.inspect.custom]`: operation `op` with the class's data.
pub(in crate::modules) fn define_inspect(
    c: &mut Context<'_>,
    holder: RootId,
    op: crate::host::shared_vm::MarkedOperation,
) -> Result<(), RootedError> {
    let key = api_member(c, api::INSPECT)?;
    let function = c.host_function_named(op.id(), "[nodejs.util.inspect.custom]")?;
    c.define_data_property_rooted(holder, key, function, true, false, true)?;
    Ok(())
}

/// A class as a declaration makes it, extending `parent` when given: a read-only `prototype`
/// and the parent class as its own prototype.
pub(in crate::modules) fn class(
    c: &mut Context<'_>,
    name: &str,
    constructor: crate::host::shared_vm::MarkedOperation,
    length: f64,
    parent: Option<RootId>,
) -> Outcome {
    let class = c.host_constructor_named(constructor.id(), name)?;
    let length = c.number(length);
    c.define_named_data_property_rooted(class, "length", length, false, false, true)?;
    let prototype = get(c, class, "prototype")?;
    c.define_named_data_property_rooted(class, "prototype", prototype, false, false, false)?;
    if let Some(parent) = parent {
        c.set_prototype_rooted(class, parent)?;
        let parent_prototype = get(c, parent, "prototype")?;
        c.set_prototype_rooted(prototype, parent_prototype)?;
    }
    Ok(class)
}

pub(in crate::modules) fn intrinsic(c: &mut Context<'_>, holder: RootId, name: &str) -> Outcome {
    match c.startup_data_property_rooted(holder, name) {
        Some(value) => Ok(value),
        None => get(c, holder, name),
    }
}

/// Node's custom inspection of a host object: `<label> <inspect(projection)>` one level
/// deeper, the receiver itself below depth zero.
pub(in crate::modules) fn inspect_as(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
    label: &str,
    projection: impl FnOnce(&mut Context<'_>) -> Outcome,
) -> Outcome {
    let depth = arg(c, args, 0);
    if number_of(c, depth).is_some_and(|depth| depth < 0.0) {
        return Ok(receiver);
    }
    let options = arg(c, args, 1);
    let copied = c.object_rooted()?;
    if c.is_object_rooted(options)? {
        let assign = api_member(c, api::OBJECT_ASSIGN)?;
        let undefined = c.undefined();
        c.call_rooted(assign, undefined, &[copied, options])?;
        let depth = get(c, options, "depth")?;
        let deeper = if is_nullish(c, depth) {
            c.null()
        } else {
            let depth = c.to_number(depth)?;
            c.number(depth - 1.0)
        };
        put(c, copied, "depth", deeper)?;
    }
    let projection = projection(c)?;
    let inspect = crate::modules::util_shared_vm::internal_inspect(c)?;
    let undefined = c.undefined();
    let text = c.call_rooted(inspect, undefined, &[projection, copied])?;
    let text = c.to_string(text)?;
    Ok(c.string_rooted(&format!("{label} {text}")))
}

/// A plain object of `fields`, in order.
pub(in crate::modules) fn plain_object(c: &mut Context<'_>, fields: &[(&str, RootId)]) -> Outcome {
    let object = c.object_rooted()?;
    for &(name, value) in fields {
        put(c, object, name, value)?;
    }
    Ok(object)
}

/// The monotonic milliseconds since the time origin.
pub(in crate::modules) fn elapsed_ms(c: &mut Context<'_>) -> f64 {
    node_state(c)
        .borrow()
        .process_control
        .performance_elapsed_ms()
}

pub(crate) fn now(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let elapsed = elapsed_ms(c);
    Ok(c.number(elapsed))
}

/// Milestone `label` in milliseconds after the time origin; -1 when not reached.
pub(in crate::modules) fn milestone_ms(
    c: &mut Context<'_>,
    label: &str,
) -> Result<f64, RootedError> {
    let ns = crate::modules::performance_binding_shared_vm::milestone_ns(c, label)?;
    if ns == UNREACHED_MILESTONE {
        return Ok(ns);
    }
    let origin = crate::modules::performance_binding_shared_vm::milestone_ns(c, "timeOrigin")?;
    Ok(ns / NANOS_PER_MILLI - origin / NANOS_PER_MILLI)
}
