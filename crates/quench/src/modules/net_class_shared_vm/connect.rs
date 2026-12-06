//! `net.Socket.connect`: argument normalization, connect options, the block list gate and
//! the refusal reported when a connection is refused before the transport runs.

use super::*;

/// The `callback` argument of `socket.connect(port, host, callback)`.
const CALLBACK_ARGUMENT: usize = 2;

/// Report a connection refusal decided before any transport request, as the transport would.
fn refuse_connect(c: &mut Context<'_>, socket: RootId, error: RootId) -> Result<(), RootedError> {
    put_bool(c, socket, "connecting", false)?;
    let data = c.array_rooted(&[socket, error])?;
    let report = c.host_function_named_with_data(
        crate::host::shared_vm::operation!("netSocketReportError"),
        "",
        data,
    )?;
    c.queue_microtask_rooted(report, &[])
}

pub(crate) fn socket_report_error(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let data = c.host_function_data()?;
    let socket = get(c, data, "0")?;
    let error = get(c, data, "1")?;
    emit(c, socket, "error", &[error])?;
    Ok(c.undefined())
}

/// `options.blockList.check(host, family)`, when a block list is supplied.
fn blocked(
    c: &mut Context<'_>,
    options: RootId,
    host: RootId,
) -> Result<Option<String>, RootedError> {
    if !c.is_object_rooted(options)? {
        return Ok(None);
    }
    let list = get(c, options, "blockList")?;
    if !c.is_object_rooted(list)? {
        return Ok(None);
    }
    let check = get(c, list, "check")?;
    if !c.is_callable_rooted(check)? {
        return Ok(None);
    }
    let host = c.to_string(host)?;
    let host = if host == "localhost" {
        "127.0.0.1".to_owned()
    } else {
        host
    };
    let address = c.string_rooted(&host);
    let family = c.string_rooted(if host.contains(':') { "ipv6" } else { "ipv4" });
    let result = c.call_rooted(check, list, &[address, family])?;
    Ok(c.truthy_rooted(result)?.then_some(host))
}

/// `connect(...)` on a socket: the endpoint plan, its options and the refusal gate.
pub(crate) fn socket_connect(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let (port, host, callback) = connect_arguments(c, args)?;
    let yes = c.boolean(true);
    let plan = invoke(c, "endpoint", &[port, host, callback, yes])?;
    let port = get(c, plan, "address")?;
    let host = get(c, plan, "host")?;
    let callback = get(c, plan, "callback")?;
    let options = get(c, plan, "options")?;
    if c.is_object_rooted(options)? {
        apply_connect_options(c, this, options)?;
    }
    if c.is_callable_rooted(callback)? {
        let event = c.string_rooted("connect");
        call_method(c, this, "once", &[event, callback])?;
    }
    put_bool(c, this, "connecting", true)?;
    if let Some(address) = blocked(c, options, host)? {
        let error = crate::modules::net_block_list::ip_blocked(c, &address)?;
        refuse_connect(c, this, error)?;
        return Ok(this);
    }
    invoke(c, "connect", &[this, port, host, options])?;
    adopt_async_id(c, this)?;
    Ok(this)
}

/// The `(port, host, callback)` of `connect(...)`, unwrapping a normalized argument array.
fn connect_arguments(
    c: &mut Context<'_>,
    args: &[RootId],
) -> Result<(RootId, RootId, RootId), RootedError> {
    let mut port = arg(c, args, 0);
    let mut host = arg(c, args, 1);
    let mut callback = arg(c, args, CALLBACK_ARGUMENT);
    let normalized = operation(c, "normalizedArgs")?;
    if c.is_array_rooted(port)? {
        let marker = c.get_property_rooted(port, normalized)?;
        if c.truthy_rooted(marker)? {
            let given = get(c, port, "1")?;
            if c.truthy_rooted(given)? {
                callback = given;
            }
            port = get(c, port, "0")?;
            host = c.undefined();
        }
    }
    Ok((port, host, callback))
}

/// Node's connect options: an integer `hints`, then `noDelay` and `keepAlive` on the socket.
fn apply_connect_options(
    c: &mut Context<'_>,
    this: RootId,
    options: RootId,
) -> Result<(), RootedError> {
    let hints = get(c, options, "hints")?;
    if !is_undefined(c, hints) {
        let integer = c
            .rooted_value(hints)
            .and_then(|value| value.as_number())
            .is_some_and(|value| value.fract() == 0.0);
        if !integer {
            return Err(crate::modules::util_shared_vm::argument_value_error(
                c,
                hints,
                "hints",
                "is invalid",
            )?);
        }
    }
    let no_delay = get(c, options, "noDelay")?;
    if !is_undefined(c, no_delay) {
        call_method(c, this, "setNoDelay", &[no_delay])?;
    }
    let keep_alive = get(c, options, "keepAlive")?;
    if !is_undefined(c, keep_alive) {
        let delay = get(c, options, "keepAliveInitialDelay")?;
        call_method(c, this, "setKeepAlive", &[keep_alive, delay])?;
    }
    Ok(())
}

/// Copy the native handle's async id onto the socket once it connects.
fn adopt_async_id(c: &mut Context<'_>, this: RootId) -> Result<(), RootedError> {
    let handle = get(c, this, "_handle")?;
    if has_method(c, handle, "getAsyncId")? {
        let async_id = call_method(c, handle, "getAsyncId", &[])?;
        let symbol = operation(c, "asyncId")?;
        c.set_property_rooted(this, symbol, async_id, this)?;
    }
    Ok(())
}
