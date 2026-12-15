//! Listening-server options: the server-side copy of the listen options and their checks.
use super::*;
use crate::modules::event_target_shared_vm::{install_members, Attrs, DataValue, Key, Member};

pub(crate) fn initialize_server(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let server = args[0];
    let generation = context.number(1.0);
    context.assign_named_property_rooted(server, "_listeningId", generation)?;
    let options = copy_server_options(context, args[1])?;
    let delay = get(context, options, "keepAliveInitialDelay")?;
    let high_water = get(context, options, "highWaterMark")?;
    for (name, value) in [
        ("options.keepAliveInitialDelay", delay),
        ("options.highWaterMark", high_water),
    ] {
        check_optional_number(context, value, name)?;
    }
    let delay = clamped_delay_seconds(context, delay)?;
    let high_water = default_high_water_mark(context, high_water)?;
    let allow = get(context, options, "allowHalfOpen")?;
    let allow = if context.truthy_rooted(allow)? {
        allow
    } else {
        context.boolean(false)
    };
    for (name, value) in [
        ("allowHalfOpen", allow),
        ("keepAliveInitialDelay", delay),
        ("highWaterMark", high_water),
    ] {
        let key = context.string_rooted(name);
        context.set_property_rooted(server, key, value, server)?;
    }
    store_server_flags(context, server, options)?;
    store_block_list(context, server, options)?;
    Ok(context.undefined())
}

/// A server options object holding the caller's own enumerable options, when they are an object.
fn copy_server_options(
    context: &mut NativeContext<'_>,
    original: RootId,
) -> Result<RootId, RootedError> {
    let options = context.object_rooted()?;
    if !context
        .rooted_value(original)
        .is_some_and(|value| value.is_null() || value.is_undefined())
        && !context.is_callable_rooted(original)?
    {
        for key in context.enumerable_own_keys_rooted(original, true, true)? {
            let value = context.get_property_rooted(original, key)?;
            install_members(
                context,
                options,
                &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
                Attrs::ENUMERABLE,
                &[value],
            )?;
        }
    }
    Ok(options)
}

/// The high-water mark to store: the stream default when the option is missing or negative.
fn default_high_water_mark(
    context: &mut NativeContext<'_>,
    high_water: RootId,
) -> Result<RootId, RootedError> {
    let object_mode = context.boolean(false);
    let undefined = context.undefined();
    if context
        .rooted_value(high_water)
        .is_some_and(|value| value.is_undefined() || value.is_null())
        || context
            .rooted_value(high_water)
            .and_then(|value| value.as_number())
            .is_some_and(|value| value < 0.0)
    {
        return super::super::stream_shared_vm::state::get_default_high_water_mark(
            context,
            undefined,
            &[object_mode],
        );
    }
    Ok(high_water)
}

/// Copies the boolean server flags and resets the connection count.
fn store_server_flags(
    context: &mut NativeContext<'_>,
    server: RootId,
    options: RootId,
) -> Result<(), RootedError> {
    for name in ["pauseOnConnect", "noDelay", "keepAlive"] {
        let value = get(context, options, name)?;
        let value = context.truthy_rooted(value)?;
        let value = context.boolean(value);
        let key = context.string_rooted(name);
        context.set_property_rooted(server, key, value, server)?;
    }
    let key = context.string_rooted("_connections");
    let zero = context.number(0.0);
    context.set_property_rooted(server, key, zero, server)?;
    Ok(())
}

/// Stores `options.blockList` after checking that it is a `net.BlockList`.
fn store_block_list(
    context: &mut NativeContext<'_>,
    server: RootId,
    options: RootId,
) -> Result<(), RootedError> {
    let block = get(context, options, "blockList")?;
    if !context.truthy_rooted(block)? {
        return Ok(());
    }
    let data = context.host_function_data()?;
    let module = get(context, data, "module")?;
    let constructor = get(context, module, "BlockList")?;
    let predicate = get(context, constructor, "isBlockList")?;
    let valid = context.call_rooted(predicate, constructor, &[block])?;
    if !context.truthy_rooted(valid)? {
        return Err(super::super::util_shared_vm::argument_type_error(
            context,
            block,
            "options.blockList",
            "net.BlockList",
        )?);
    }
    let key = context.string_rooted("blockList");
    context.set_property_rooted(server, key, block, server)?;
    Ok(())
}
