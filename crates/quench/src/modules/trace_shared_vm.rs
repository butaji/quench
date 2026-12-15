//! `trace_events` (`lib/trace_events.js`) and the internal bindings the host serves.
//!
//! A `Tracing` keeps its handle, categories and category snapshot in a private slot; the
//! process retains each enabled one (`TraceState::enabled`).
use super::trace_state::EnabledTracing;
use crate::host::shared_vm::{MarkedOperation, marked_operation};
use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use crate::modules::js::{
    FIFTH_ARGUMENT, FOURTH_ARGUMENT, THIRD_ARGUMENT, call_method, get, is_undefined, node_state,
};
use crate::modules::node_errors_shared_vm::{ErrorClass, throw_plain_coded};
use quench_runtime::{NativeContext, RootId, RootedError};
#[path = "trace_shared_vm/bindings.rs"]
mod bindings;
#[path = "trace_shared_vm/cjs.rs"]
mod cjs;
#[path = "trace_shared_vm/host_bindings.rs"]
mod host_bindings;
#[path = "trace_shared_vm/tracing.rs"]
mod tracing;
pub(crate) use bindings::*;
pub(crate) use cjs::*;
pub(crate) use host_bindings::*;
pub(crate) use tracing::*;

const MAX_ENABLED_TRACING_WITHOUT_WARNING: usize = 10;
const MAX_SAFE_HANDLE: u64 = (1u64 << 53) - 1;
/// `[columns, rows]`, the two slots of a `getWindowSize` result, both zeroed off a TTY.
const WINDOW_SIZE_SLOTS: i32 = 2;

fn put(
    context: &mut NativeContext<'_>,
    object: RootId,
    name: &str,
    value: RootId,
) -> Result<(), RootedError> {
    let key = context.string_rooted(name);
    install_members(
        context,
        object,
        &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[value],
    )
    .map_err(|_| RootedError::host(format!("cannot define native state {name}")))
}
fn brand(
    context: &mut NativeContext<'_>,
    object: RootId,
    member: &str,
) -> Result<RootId, RootedError> {
    let api = context.host_function_data()?;
    let slot = get(context, api, "slot")?;
    let state = if context.is_object_rooted(object)? {
        context.get_property_rooted(object, slot)?
    } else {
        context.undefined()
    };
    if is_undefined(context, state) {
        let error = context.type_error_rooted(
            &quench_runtime::private_refusals::undeclared_private_read_message(&format!(
                "#{member}"
            )),
        )?;
        return Err(context.throw(error));
    }
    Ok(state)
}
fn handle(context: &mut NativeContext<'_>, state: RootId) -> Result<u64, RootedError> {
    let value = get(context, state, "handle")?;
    context
        .rooted_value(value)
        .and_then(|v| v.as_number())
        .map(|v| v as u64)
        .ok_or_else(|| RootedError::host("invalid native tracing handle"))
}
/// The current `length` of an array-like, re-read on every use as the guest may change it.
fn array_length(context: &mut NativeContext<'_>, array: RootId) -> Result<usize, RootedError> {
    let length = get(context, array, "length")?;
    Ok(context
        .rooted_value(length)
        .and_then(|v| v.as_number())
        .unwrap_or(0.0) as usize)
}

fn string_array(
    context: &mut NativeContext<'_>,
    array: RootId,
    validate: bool,
) -> Result<Vec<String>, RootedError> {
    if !context.is_array_rooted(array)? {
        return Err(super::util_shared_vm::argument_type_error(
            context,
            array,
            "options.categories",
            "Array",
        )?);
    }
    if validate {
        get(context, array, "length")?;
    }
    let mut strings = Vec::new();
    let mut index = 0usize;
    while index < array_length(context, array)? {
        let key = context.string_rooted(&index.to_string());
        let value = context.get_property_rooted(array, key)?;
        if validate && context.string_text(value)?.is_none() {
            let received = context.get_property_rooted(array, key)?;
            return Err(super::util_shared_vm::argument_type_error(
                context,
                received,
                &format!("options.categories[{index}]"),
                "string",
            )?);
        }
        if !validate {
            strings.push(context.to_string(value)?);
        }
        index += 1;
    }
    Ok(strings)
}

pub(crate) fn module(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    // Node disables trace_events inside Worker isolates because the tracing
    // provider is owned by the process main thread. Keep the module unavailable
    // in the same way instead of exposing an isolated per-worker trace facade.
    if node_state(context).borrow().modules.messaging.is_worker() {
        return Err(throw_plain_coded(
            context,
            ErrorClass::Error,
            crate::modules::codes::TRACE_EVENTS_UNAVAILABLE,
            "Trace events are unavailable",
        ));
    }
    let global = context.global_root()?;
    let api = context.null_object_rooted()?;
    let slot = context.private_symbol_rooted(Some("Tracing"));
    put(context, api, "slot", slot)?;
    let join = array_join(context, global)?;
    put(context, api, "join", join)?;
    let class = context.host_constructor_named_with_data(
        crate::host::shared_vm::operation!("traceInitialize"),
        "Tracing",
        api,
    )?;
    let prototype = get(context, class, "prototype")?;
    define_tracing_prototype(context, global, prototype, api)?;
    put(context, api, "constructor", class)?;
    let module = context.object_rooted()?;
    for (name, operation) in MODULE_FUNCTIONS {
        let function = context.host_function_named_with_data(operation.id(), name, api)?;
        put(context, module, name, function)?;
    }
    Ok(module)
}

/// `Array.prototype.join`, the separator the trace buffers are joined with.
fn array_join(context: &mut NativeContext<'_>, global: RootId) -> Result<RootId, RootedError> {
    let array = get(context, global, "Array")?;
    let array_prototype = get(context, array, "prototype")?;
    context
        .startup_data_property_rooted(array_prototype, "join")
        .map_or_else(|| get(context, array_prototype, "join"), Ok)
}

/// `Tracing.prototype`: its methods, its getters and its inspect hook.
fn define_tracing_prototype(
    context: &mut NativeContext<'_>,
    global: RootId,
    prototype: RootId,
    api: RootId,
) -> Result<(), RootedError> {
    for (name, operation) in TRACING_METHODS {
        let function = context.host_function_named_with_data(operation.id(), name, api)?;
        let install_key = context.string_rooted(name);
        install_members(
            context,
            prototype,
            &[Member::Data(
                Key::Rooted(install_key),
                DataValue::Capture(0),
            )],
            Attrs::HIDDEN,
            &[function],
        )?;
    }
    for (name, operation) in TRACING_GETTERS {
        let getter =
            context.host_function_named_with_data(operation.id(), &format!("get {name}"), api)?;
        let key = context.string_rooted(name);
        install_members(
            context,
            prototype,
            &[Member::AccessorValues {
                key: Key::Rooted(key),
                get: Some(0),
                set: None,
            }],
            Attrs::CONFIGURABLE,
            &[getter],
        )?;
    }
    define_inspect(context, global, prototype, api)
}

/// `Tracing.prototype[Symbol.for('nodejs.util.inspect.custom')]`.
fn define_inspect(
    context: &mut NativeContext<'_>,
    global: RootId,
    prototype: RootId,
    api: RootId,
) -> Result<(), RootedError> {
    let symbol = get(context, global, "Symbol")?;
    let symbol_for = get(context, symbol, "for")?;
    let inspect_name = context.string_rooted("nodejs.util.inspect.custom");
    let inspect_symbol = context.call_rooted(symbol_for, symbol, &[inspect_name])?;
    let inspect = context.host_function_named_with_data(
        crate::host::shared_vm::operation!("traceInspect"),
        "[nodejs.util.inspect.custom]",
        api,
    )?;
    install_members(
        context,
        prototype,
        &[Member::Data(
            Key::Rooted(inspect_symbol),
            DataValue::Capture(0),
        )],
        Attrs::HIDDEN,
        &[inspect],
    )?;
    Ok(())
}

/// `Tracing.prototype`'s methods and getters, and the module's functions.
const TRACING_METHODS: [(&str, MarkedOperation); 2] = [
    ("enable", marked_operation!("traceEnable")),
    ("disable", marked_operation!("traceDisable")),
];
const TRACING_GETTERS: [(&str, MarkedOperation); 2] = [
    ("enabled", marked_operation!("traceEnabled")),
    ("categories", marked_operation!("traceCategories")),
];
const MODULE_FUNCTIONS: [(&str, MarkedOperation); 2] = [
    ("createTracing", marked_operation!("traceCreate")),
    (
        "getEnabledCategories",
        marked_operation!("traceGetEnabledCategories"),
    ),
];

/// `getWindowSize(size)`: `size` filled with no columns and no rows.
pub(crate) fn tty_wrap_get_window_size(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    if let Some(&size) = args
        .first()
        .filter(|&&size| context.is_object_rooted(size).unwrap_or(false))
    {
        for index in 0..WINDOW_SIZE_SLOTS {
            let key = context.number(f64::from(index));
            let zero = context.number(0.0);
            context.set_property_rooted(size, key, zero, size)?;
        }
    }
    Ok(context.number(UV_OK))
}

/// The `id` argument: `null` and `undefined` mean the event has no id.
fn optional_id(
    context: &mut NativeContext<'_>,
    raw_id: RootId,
) -> Result<Option<u64>, RootedError> {
    if context
        .rooted_value(raw_id)
        .is_some_and(|v| v.is_null() || v.is_undefined())
    {
        return Ok(None);
    }
    Ok(Some(int32(context, raw_id, "id")? as i64 as u64))
}

/// The `data` argument as JSON; an absent or undefined value yields `{}`.
fn event_data(
    context: &mut NativeContext<'_>,
    raw_data: RootId,
) -> Result<serde_json::Value, RootedError> {
    let mut data = serde_json::json!({});
    if !is_undefined(context, raw_data) {
        let serialized = context.stringify_json_rooted(raw_data)?;
        if !is_undefined(context, serialized) {
            let serialized = context.to_string(serialized)?;
            data["data"] =
                serde_json::from_str(&serialized).map_err(|e| RootedError::host(e.to_string()))?;
        }
    }
    Ok(data)
}

pub(crate) fn record(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    use super::trace_state::Phase;
    let absent = context.undefined();
    let category = required_string(context, args.get(1).copied().unwrap_or(absent), "category")?;
    if !node_state(context)
        .borrow()
        .modules
        .trace
        .category_enabled(&category)
    {
        return Ok(context.boolean(false));
    }
    let phase = int32(context, args.first().copied().unwrap_or(absent), "phase")? as u8;
    let name = required_string(
        context,
        args.get(THIRD_ARGUMENT).copied().unwrap_or(absent),
        "name",
    )?;
    let raw_id = args.get(FOURTH_ARGUMENT).copied().unwrap_or(absent);
    let id = optional_id(context, raw_id)?;
    if name.is_empty() {
        let error = context.type_error_rooted("Trace event name must not be an empty string.")?;
        return Err(context.throw(error));
    }
    let data = event_data(context, args.get(FIFTH_ARGUMENT).copied().unwrap_or(absent))?;
    node_state(context).borrow_mut().modules.trace.record(
        &category,
        &name,
        Phase::from_code(phase),
        id,
        data,
    );
    Ok(context.boolean(true))
}
