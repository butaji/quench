//! Socket option requests and their cached Node-visible transitions.
use crate::modules::event_target_shared_vm::{install_members, Attrs, DataValue, Key, Member};
use quench_runtime::{NativeArithmetic, NativeContext, RootId, RootedError};

pub(crate) use quench_runtime::units::MILLISECONDS_PER_SECOND;
#[path = "net_socket_options/server.rs"]
mod server;
pub(crate) use server::initialize_server;
pub(super) const SIGNED_INTEGER_MASK: f64 = -1.0;
const FIELDS: [(&str, &str); 5] = [
    ("noDelay", "kSetNoDelay"),
    ("keepAlive", "kSetKeepAlive"),
    ("initialDelay", "kSetKeepAliveInitialDelay"),
    ("interval", "kSetKeepAliveInterval"),
    ("count", "kSetKeepAliveCount"),
];

use crate::modules::js::{get, node_state};
fn field(
    context: &mut NativeContext<'_>,
    data: RootId,
    socket: RootId,
    name: &str,
) -> Result<RootId, RootedError> {
    let key = get(context, data, name)?;
    context.get_property_rooted(socket, key)
}
fn set(
    context: &mut NativeContext<'_>,
    data: RootId,
    socket: RootId,
    name: &str,
    value: RootId,
) -> Result<(), RootedError> {
    let key = get(context, data, name)?;
    context.set_property_rooted(socket, key, value, socket)?;
    Ok(())
}
fn seconds(context: &mut NativeContext<'_>, value: RootId) -> Result<RootId, RootedError> {
    let scale = context.number(MILLISECONDS_PER_SECOND);
    let quotient = context.arithmetic_rooted(NativeArithmetic::Divide, value, scale)?;
    let mask = context.number(SIGNED_INTEGER_MASK);
    // Bitwise AND with all signed bits applies the shared ToInt32 conversion.
    context.arithmetic_rooted(NativeArithmetic::BitwiseAnd, quotient, mask)
}

/// Clamps a negative delay to zero, then converts it with `seconds`.
fn clamped_delay_seconds(
    context: &mut NativeContext<'_>,
    delay: RootId,
) -> Result<RootId, RootedError> {
    let delay = if context
        .rooted_value(delay)
        .and_then(|value| value.as_number())
        .is_some_and(|value| value < 0.0)
    {
        context.number(0.0)
    } else {
        delay
    };
    seconds(context, delay)
}

/// Rejects any value that is neither undefined nor a number.
fn check_optional_number(
    context: &mut NativeContext<'_>,
    value: RootId,
    name: &str,
) -> Result<(), RootedError> {
    if !context
        .rooted_value(value)
        .is_some_and(|value| value.is_undefined())
        && context
            .rooted_value(value)
            .and_then(|value| value.as_number())
            .is_none()
    {
        return Err(super::util_shared_vm::argument_type_error(
            context, value, name, "number",
        )?);
    }
    Ok(())
}

/// Reads `options.keepAliveInitialDelay` as the seconds value stored in the socket.
fn initial_delay(context: &mut NativeContext<'_>, options: RootId) -> Result<RootId, RootedError> {
    let delay = get(context, options, "keepAliveInitialDelay")?;
    check_optional_number(context, delay, "options.keepAliveInitialDelay")?;
    clamped_delay_seconds(context, delay)
}

pub(crate) fn install(
    context: &mut NativeContext<'_>,
    internal_net: RootId,
) -> Result<[RootId; 4], RootedError> {
    let data = context.object_rooted()?;
    for (name, description) in FIELDS {
        let key = context.string_rooted(name);
        // The public net facade and internal/net consumers must observe the
        // same symbols. Creating new symbols with matching descriptions
        // breaks lookups such as tls.connect() option forwarding.
        let symbol_key = context.string_rooted(description);
        let symbol = context.get_property_rooted(internal_net, symbol_key)?;
        install_members(
            context,
            data,
            &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
            Attrs::of(&[]),
            &[symbol],
        )?;
    }
    let retained = context.retain(data)?;
    node_state(context).borrow_mut().net.socket_option_keys = Some(retained);
    let initialize = context.host_function_with_data(
        crate::host::shared_vm::operation!("netSocketInitializeOptions"),
        data,
    )?;
    let no_delay = context.host_function_with_data(
        crate::host::shared_vm::operation!("netSocketSetNoDelay"),
        data,
    )?;
    let keep_alive = context.host_function_with_data(
        crate::host::shared_vm::operation!("netSocketSetKeepAlive"),
        data,
    )?;
    let server = context.host_function_with_data(
        crate::host::shared_vm::operation!("netServerInitializeOptions"),
        data,
    )?;
    Ok([
        initialize,
        super::net_internal_shared_vm::method(context, no_delay, "setNoDelay")?,
        super::net_internal_shared_vm::method(context, keep_alive, "setKeepAlive")?,
        server,
    ])
}

pub(crate) fn initialize(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let data = context.host_function_data()?;
    for (field_name, option) in [("noDelay", "noDelay"), ("keepAlive", "keepAlive")] {
        let value = get(context, args[1], option)?;
        let value = context.truthy_rooted(value)?;
        let value = context.boolean(value);
        set(context, data, args[0], field_name, value)?;
    }
    let delay = initial_delay(context, args[1])?;
    set(context, data, args[0], "initialDelay", delay)?;
    // Node's child_process handle conversion wraps an SCM_RIGHTS TCP handle
    // in `new net.Socket({ handle })`. The raw TCP handle has a transport id,
    // but the new public Socket also needs that id so its write/destroy paths
    // can reach the adopted transport.
    let socket = args[0];
    let handle = get(context, socket, "_handle")?;
    if let Some(id) = super::net_reference_shared_vm::optional_handle_id(context, handle)? {
        let already_registered = node_state(context).borrow().net.sockets.contains_key(&id);
        if !already_registered {
            super::net_shared_vm::register_socket(context, socket, id)?;
        }
    }
    Ok(context.undefined())
}

pub(crate) fn no_delay(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let socket = args[0];
    let input = args[1];
    let enable = if context
        .rooted_value(input)
        .is_some_and(|value| value.is_undefined())
    {
        true
    } else {
        context.truthy_rooted(input)?
    };
    let enable = context.boolean(enable);
    let data = context.host_function_data()?;
    let handle = get(context, socket, "_handle")?;
    if !context.truthy_rooted(handle)? {
        set(context, data, socket, "noDelay", enable)?;
        return Ok(socket);
    }
    let handle = get(context, socket, "_handle")?;
    let method = get(context, handle, "setNoDelay")?;
    if context.truthy_rooted(method)? {
        let previous = field(context, data, socket, "noDelay")?;
        if !context.strict_equal_rooted(enable, previous)? {
            set(context, data, socket, "noDelay", enable)?;
            let handle = get(context, socket, "_handle")?;
            let method = get(context, handle, "setNoDelay")?;
            context.call_rooted(method, handle, &[enable])?;
        }
    }
    Ok(socket)
}

pub(crate) fn keep_alive(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let socket = args[0];
    let [enable, delay, interval, count] = keep_alive_request(context, args)?;
    let enabled = context.truthy_rooted(enable)?;
    let enable = context.boolean(enabled);
    let delay = clamped_delay_seconds(context, delay)?;
    let interval = if context
        .rooted_value(interval)
        .is_some_and(|value| value.is_undefined())
    {
        interval
    } else {
        seconds(context, interval)?
    };
    let data = context.host_function_data()?;
    let handle = get(context, socket, "_handle")?;
    if !context.truthy_rooted(handle)? {
        store_keep_alive(context, data, socket, [enable, delay, interval, count])?;
        return Ok(socket);
    }
    let handle = get(context, socket, "_handle")?;
    let method = get(context, handle, "setKeepAlive")?;
    if !context.truthy_rooted(method)? {
        return Ok(socket);
    }
    let timing = [delay, interval, count];
    if !keep_alive_changed(context, data, socket, enable, enabled, timing)? {
        return Ok(socket);
    }
    store_keep_alive(context, data, socket, [enable, delay, interval, count])?;
    let handle = get(context, socket, "_handle")?;
    let method = get(context, handle, "setKeepAlive")?;
    context.call_rooted(method, handle, &[enable, delay, interval, count])?;
    Ok(socket)
}

/// Reads the `[enable, initialDelay, interval, count]` request, taken from an options object
/// when the first argument is one.
fn keep_alive_request(
    context: &mut NativeContext<'_>,
    args: &[RootId],
) -> Result<[RootId; 4], RootedError> {
    let &[mut enable, mut delay, mut interval, mut count]: &[RootId; 4] =
        args[1..].first_chunk().expect("setKeepAlive arguments");
    if !context
        .rooted_value(enable)
        .is_some_and(|value| value.is_null())
        && context.is_object_rooted(enable)?
    {
        let options = enable;
        enable = get(context, options, "enable")?;
        delay = get(context, options, "initialDelay")?;
        interval = get(context, options, "interval")?;
        count = get(context, options, "count")?;
    }
    Ok([enable, delay, interval, count])
}

/// Whether a keep-alive request differs from the socket's stored state. Timing only matters
/// while keep-alive stays enabled.
fn keep_alive_changed(
    context: &mut NativeContext<'_>,
    data: RootId,
    socket: RootId,
    enable: RootId,
    enabled: bool,
    timing: [RootId; 3],
) -> Result<bool, RootedError> {
    let previous = field(context, data, socket, "keepAlive")?;
    if !context.strict_equal_rooted(enable, previous)? {
        return Ok(true);
    }
    if !enabled {
        return Ok(false);
    }
    for (name, value) in ["initialDelay", "interval", "count"]
        .into_iter()
        .zip(timing)
    {
        let previous = field(context, data, socket, name)?;
        if !context.strict_equal_rooted(value, previous)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Stores the keep-alive fields on the socket's option object.
fn store_keep_alive(
    context: &mut NativeContext<'_>,
    data: RootId,
    socket: RootId,
    [enable, delay, interval, count]: [RootId; 4],
) -> Result<(), RootedError> {
    for (name, value) in [
        ("keepAlive", enable),
        ("initialDelay", delay),
        ("interval", interval),
        ("count", count),
    ] {
        set(context, data, socket, name, value)?;
    }
    Ok(())
}

pub(crate) fn accepted_options(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let options = context.object_rooted()?;
    let server = args[0];
    for (name, source) in [
        ("allowHalfOpen", "allowHalfOpen"),
        ("pauseOnCreate", "pauseOnConnect"),
        ("readableHighWaterMark", "highWaterMark"),
        ("writableHighWaterMark", "highWaterMark"),
    ] {
        let value = get(context, server, source)?;
        let key = context.string_rooted(name);
        install_members(
            context,
            options,
            &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
            Attrs::ENUMERABLE,
            &[value],
        )?;
    }
    Ok(options)
}

pub(crate) fn apply_accepted(
    context: &mut NativeContext<'_>,
    server: RootId,
    socket: RootId,
    handle: RootId,
) -> Result<(), RootedError> {
    let data = node_state(context)
        .borrow()
        .net
        .socket_option_keys
        .ok_or_else(|| RootedError::host("socket option keys missing"))?;
    let no_delay = get(context, server, "noDelay")?;
    if context.truthy_rooted(no_delay)? {
        let method = get(context, handle, "setNoDelay")?;
        if context.truthy_rooted(method)? {
            let enabled = context.boolean(true);
            set(context, data, socket, "noDelay", enabled)?;
            context.call_rooted(method, handle, &[enabled])?;
        }
    }
    let keep_alive = get(context, server, "keepAlive")?;
    if context.truthy_rooted(keep_alive)? {
        let method = get(context, handle, "setKeepAlive")?;
        if context.truthy_rooted(method)? {
            let enabled = context.boolean(true);
            let delay = get(context, server, "keepAliveInitialDelay")?;
            set(context, data, socket, "keepAlive", enabled)?;
            set(context, data, socket, "initialDelay", delay)?;
            context.call_rooted(method, handle, &[enabled, delay])?;
        }
    }
    Ok(())
}

pub(crate) fn apply_connected(
    context: &mut NativeContext<'_>,
    socket: RootId,
) -> Result<(), RootedError> {
    let data = node_state(context)
        .borrow()
        .net
        .socket_option_keys
        .ok_or_else(|| RootedError::host("socket option keys missing"))?;
    let no_delay = field(context, data, socket, "noDelay")?;
    if context.truthy_rooted(no_delay)? {
        let handle = get(context, socket, "_handle")?;
        let method = get(context, handle, "setNoDelay")?;
        if context.truthy_rooted(method)? {
            let handle = get(context, socket, "_handle")?;
            let method = get(context, handle, "setNoDelay")?;
            let enabled = context.boolean(true);
            context.call_rooted(method, handle, &[enabled])?;
        }
    }
    let keep_alive = field(context, data, socket, "keepAlive")?;
    if context.truthy_rooted(keep_alive)? {
        let handle = get(context, socket, "_handle")?;
        let method = get(context, handle, "setKeepAlive")?;
        if context.truthy_rooted(method)? {
            let handle = get(context, socket, "_handle")?;
            let method = get(context, handle, "setKeepAlive")?;
            let enabled = context.boolean(true);
            let delay = field(context, data, socket, "initialDelay")?;
            let interval = field(context, data, socket, "interval")?;
            let count = field(context, data, socket, "count")?;
            context.call_rooted(method, handle, &[enabled, delay, interval, count])?;
        }
    }
    Ok(())
}
