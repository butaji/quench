//! The `Tracing` class of `trace_events` and its category queries: creating and enabling a
//! handle, its categories, and the per-category buffers.

use super::*;
use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use crate::modules::node_errors_shared_vm::{ErrorClass, throw_plain_coded};

pub(crate) fn create(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let absent = context.undefined();
    let options = args.first().copied().unwrap_or(absent);
    if !context.is_object_rooted(options)? || context.is_array_rooted(options)? {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            context, options, "options", "Object",
        )?);
    }
    let categories = get(context, options, "categories")?;
    string_array(context, categories, true)?;
    let categories = get(context, options, "categories")?;
    let length = get(context, categories, "length")?;
    let zero = context.number(0.0);
    if !context.greater_than_rooted(length, zero)? {
        return Err(throw_plain_coded(
            context,
            ErrorClass::TypeError,
            crate::modules::codes::TRACE_EVENTS_CATEGORY_REQUIRED,
            "At least one category is required",
        ));
    }
    let original = get(context, options, "categories")?;
    let api = context.host_function_data()?;
    let constructor = get(context, api, "constructor")?;
    context.construct_rooted(constructor, constructor, &[original])
}

/// `new Tracing(categories)`: its handle, `categories` and their snapshot in its slot.
pub(crate) fn initialize(
    context: &mut NativeContext<'_>,
    object: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let absent = context.undefined();
    let original = args.first().copied().unwrap_or(absent);
    let snapshot = string_array(context, original, false)?;
    let roots: Vec<_> = snapshot.iter().map(|s| context.string_rooted(s)).collect();
    let snapshot = context.array_rooted(&roots)?;
    let shared = node_state(context);
    let id = {
        let mut shared = shared.borrow_mut();
        let id = shared.modules.trace.next_handle;
        if id > MAX_SAFE_HANDLE {
            return Err(RootedError::host("tracing handle space exhausted"));
        }
        shared.modules.trace.next_handle += 1;
        id
    };
    let api = context.host_function_data()?;
    let state = context.null_object_rooted()?;
    let id = context.number(id as f64);
    put(context, state, "handle", id)?;
    put(context, state, "original", original)?;
    put(context, state, "snapshot", snapshot)?;
    let slot = get(context, api, "slot")?;
    install_members(
        context,
        object,
        &[Member::Data(Key::Rooted(slot), DataValue::Capture(0))],
        Attrs::of(&[]),
        &[state],
    )?;
    Ok(absent)
}

pub(crate) fn enable(
    context: &mut NativeContext<'_>,
    object: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let absent = context.undefined();
    let state = brand(context, object, "enabled")?;
    let id = handle(context, state)?;
    let shared = node_state(context);
    if shared.borrow().modules.trace.enabled.contains_key(&id) {
        return Ok(absent);
    }
    let snapshot = get(context, state, "snapshot")?;
    let categories = string_array(context, snapshot, false)?;
    let retained = context.retain(object)?;
    if !categories.is_empty() {
        let directory = shared.borrow().cwd.path();
        shared.borrow_mut().modules.trace.activate(&directory);
    }
    shared.borrow_mut().modules.trace.enabled.insert(
        id,
        EnabledTracing {
            retained,
            categories,
        },
    );
    refresh_category_buffers(context)?;
    if shared.borrow().modules.trace.enabled.len() > MAX_ENABLED_TRACING_WITHOUT_WARNING {
        let global = context.global_root()?;
        let process = get(context, global, "process")?;
        let message = context.string_rooted("Possible trace_events memory leak detected. There are more than 10 enabled Tracing objects.");
        call_method(context, process, "emitWarning", &[message])?;
    }
    Ok(absent)
}

pub(crate) fn disable(
    context: &mut NativeContext<'_>,
    object: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let absent = context.undefined();
    let state = brand(context, object, "enabled")?;
    let id = handle(context, state)?;
    let shared = node_state(context);
    let removed = shared.borrow_mut().modules.trace.enabled.remove(&id);
    if let Some(entry) = removed {
        context.release_root(entry.retained);
    }
    refresh_category_buffers(context)?;
    Ok(absent)
}

pub(crate) fn enabled(
    context: &mut NativeContext<'_>,
    object: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let state = brand(context, object, "enabled")?;
    let id = handle(context, state)?;
    let enabled = node_state(context)
        .borrow()
        .modules
        .trace
        .enabled
        .contains_key(&id);
    Ok(context.boolean(enabled))
}

pub(crate) fn categories(
    context: &mut NativeContext<'_>,
    object: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let state = brand(context, object, "categories")?;
    let original = get(context, state, "original")?;
    let api = context.host_function_data()?;
    let join = get(context, api, "join")?;
    let separator = context.string_rooted(",");
    context.call_rooted(join, original, &[separator])
}

pub(crate) fn get_enabled_categories(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let categories = node_state(context)
        .borrow()
        .modules
        .trace
        .enabled_categories();
    Ok(match categories {
        Some(text) => context.string_rooted(&text),
        None => context.undefined(),
    })
}

pub(crate) fn inspect(
    context: &mut NativeContext<'_>,
    object: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let absent = context.undefined();
    let depth = args.first().copied().unwrap_or(absent);
    if context
        .rooted_value(depth)
        .and_then(|v| v.as_number())
        .is_some_and(|v| v < 0.0)
    {
        return Ok(object);
    }
    let enabled = get(context, object, "enabled")?;
    let categories = get(context, object, "categories")?;
    let projection = context.object_rooted()?;
    put(context, projection, "enabled", enabled)?;
    put(context, projection, "categories", categories)?;
    let inspect = crate::modules::util_shared_vm::internal_inspect(context)?;
    let text = context.call_rooted(inspect, absent, &[projection])?;
    let text = context.to_string(text)?;
    Ok(context.string_rooted(&format!("Tracing {text}")))
}

pub(crate) fn category_enabled(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let absent = context.undefined();
    let category = required_string(context, args.first().copied().unwrap_or(absent), "category")?;
    let enabled = node_state(context)
        .borrow()
        .modules
        .trace
        .category_enabled(&category);
    Ok(context.boolean(enabled))
}

pub(crate) fn category_buffer(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let absent = context.undefined();
    let category = required_string(context, args.first().copied().unwrap_or(absent), "category")?;
    let enabled = node_state(context)
        .borrow()
        .modules
        .trace
        .category_enabled(&category);
    let buffer = context.uint8_array_rooted(&[u8::from(enabled)])?;
    let weak = context.host_weak_root(buffer)?;
    node_state(context)
        .borrow_mut()
        .modules
        .trace
        .category_buffers
        .push((category, weak));
    Ok(buffer)
}

pub(super) fn refresh_category_buffers(context: &mut NativeContext<'_>) -> Result<(), RootedError> {
    let shared = node_state(context);
    let mut buffers = std::mem::take(&mut shared.borrow_mut().modules.trace.category_buffers);
    let key = context.string_rooted("0");
    let mut result = Ok(());
    buffers.retain(|(category, weak)| {
        // Preserve remaining registrations if a core write fails. The Rust
        // borrow never crosses VM entry, and the registry is restored below.
        if result.is_err() {
            return true;
        }
        if let Some(buffer) = context.resolve_host_weak_root(*weak) {
            let enabled = shared.borrow().modules.trace.category_enabled(category);
            let value = context.number(f64::from(u8::from(enabled)));
            result = context
                .set_property_rooted(buffer, key, value, buffer)
                .map(|_| ());
            true
        } else {
            context.release_host_weak_root(*weak);
            false
        }
    });
    shared.borrow_mut().modules.trace.category_buffers = buffers;
    result
}
