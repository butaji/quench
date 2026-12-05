//! `send` and `sendto`: argument shapes, the destination lookup and handing the datagram to the handle.

use super::*;

/// `send(msg[, offset, length], port[, address][, callback])`.
pub(crate) fn send(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let state = state(c, this)?;
    let connected = phase::<ConnectState>(c, state)? == ConnectState::Connected;
    let (buffer, port, address, callback) = send_arguments(c, connected, args)?;
    let list = datagram_buffers(c, buffer)?;
    let (port, address, callback) = destination(c, connected, port, address, callback)?;
    running_handle(c, this)?;
    bind_implicitly(c, this, state)?;
    let list = datagram_list(c, list)?;
    if phase::<BindState>(c, state)? != BindState::Bound {
        let pending = closure(
            c,
            crate::host::shared_vm::operation!("dgramQueuedSend"),
            &[this, list, port, address, callback],
        )?;
        enqueue(c, this, pending)?;
        return Ok(c.undefined());
    }
    let resolved = closure(
        c,
        crate::host::shared_vm::operation!("dgramAfterSendLookup"),
        &[this, list, address, port, callback],
    )?;
    if connected {
        let null = c.null();
        let undefined = c.undefined();
        c.call_rooted(resolved, undefined, &[null, null])?;
    } else {
        let handle = handle(c, state)?;
        call_method(c, handle, "lookup", &[address, resolved])?;
    }
    Ok(c.undefined())
}

/// `send`'s positional arguments as Node reads them for a connected or unconnected socket:
/// `(buffer, port, address, callback)`.
fn send_arguments(
    c: &mut Context<'_>,
    connected: bool,
    args: &[RootId],
) -> Result<(RootId, RootId, RootId, RootId), RootedError> {
    let args = args_of(c, args);
    if connected {
        connected_arguments(c, args)
    } else {
        unconnected_arguments(c, args)
    }
}

/// `send` on an unconnected socket: the destination is positional, and a buffer followed by
/// an address or a port makes the slice form.
fn unconnected_arguments(
    c: &mut Context<'_>,
    [
        mut buffer,
        offset,
        length,
        mut port,
        mut address,
        mut callback,
    ]: [RootId; 6],
) -> Result<(RootId, RootId, RootId, RootId), RootedError> {
    if c.truthy_rooted(address)? || (c.truthy_rooted(port)? && !c.is_callable_rooted(port)?) {
        buffer = slice_buffer(c, buffer, offset, length)?;
    } else {
        callback = port;
        port = offset;
        address = length;
    }
    Ok((buffer, port, address, callback))
}

/// `send` on a connected socket: the destination is implicit, so a port or address given is
/// an error.
fn connected_arguments(
    c: &mut Context<'_>,
    [mut buffer, offset, length, mut port, address, _]: [RootId; 6],
) -> Result<(RootId, RootId, RootId, RootId), RootedError> {
    let callback;
    if number_option(c, length).is_some() {
        buffer = slice_buffer(c, buffer, offset, length)?;
        if c.is_callable_rooted(port)? {
            callback = port;
            port = c.null();
        } else {
            callback = address;
        }
    } else {
        callback = offset;
    }
    if c.truthy_rooted(port)? || c.truthy_rooted(address)? {
        return Err(crate::modules::node_errors_shared_vm::throw_coded_error(
            c,
            crate::modules::codes::SOCKET_DGRAM_IS_CONNECTED,
            "Already connected",
        ));
    }
    Ok((buffer, port, address, callback))
}

/// The buffers of a `send` argument, or ERR_INVALID_ARG_TYPE for a value that is not bytes.
fn datagram_buffers(c: &mut Context<'_>, buffer: RootId) -> Result<Vec<RootId>, RootedError> {
    let Some(list) = buffer_list(c, buffer)? else {
        return Err(
            crate::modules::util_shared_vm::argument_type_error_with_expected(
                c,
                buffer,
                "buffer list arguments",
                BUFFER_TYPES,
            )?,
        );
    };
    Ok(list)
}

/// The destination of a `send`: the port of an unconnected socket, the callback, and the
/// address (a function there is the callback). Returns `(port, address, callback)`.
fn destination(
    c: &mut Context<'_>,
    connected: bool,
    port: RootId,
    mut address: RootId,
    mut callback: RootId,
) -> Result<(RootId, RootId, RootId), RootedError> {
    let port = if connected {
        port
    } else {
        validate_port(c, port, false)?
    };
    if !c.is_callable_rooted(callback)? {
        callback = c.undefined();
    }
    if c.is_callable_rooted(address)? {
        callback = address;
        address = c.undefined();
    } else if !is_nullish(c, address) && c.string_text(address)?.is_none() {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            c, address, "address", "string",
        )?);
    }
    Ok((port, address, callback))
}

/// The datagram's buffers as an array; an empty message is one zero-length Buffer.
fn datagram_list(c: &mut Context<'_>, mut list: Vec<RootId>) -> Outcome {
    if list.is_empty() {
        let class = buffer_class(c)?;
        let zero = c.number(0.0);
        list.push(call_method(c, class, "alloc", &[zero])?);
    }
    c.array_rooted(&list)
}

/// `sendto(buffer, offset, length, port, address, callback)`: `send` with every position
/// required.
pub(crate) fn send_to(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let [_, offset, length, port, address] = args_of(c, args);
    for (value, name) in [(offset, "offset"), (length, "length"), (port, "port")] {
        if number_option(c, value).is_none() {
            return Err(crate::modules::util_shared_vm::argument_type_error(
                c, value, name, "number",
            )?);
        }
    }
    if c.string_text(address)?.is_none() {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            c, address, "address", "string",
        )?);
    }
    send(c, this, args)
}

pub(crate) fn queued_send(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let [socket, list, port, address, callback] = captures(c)?;
    call_method(c, socket, "send", &[list, port, address, callback])
}

/// `doSend`: the destination resolved, hand the datagram to the handle.
pub(crate) fn after_send_lookup(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [socket, list, address, port, callback] = captures(c)?;
    let (error, ip) = (arg(c, args, 0), arg(c, args, 1));
    let callback = c.is_callable_rooted(callback)?.then_some(callback);
    if c.truthy_rooted(error)? {
        report_lookup_error(c, socket, callback, error)?;
        return Ok(c.undefined());
    }
    let state = state(c, socket)?;
    let handle = handle(c, state)?;
    if is_nullish(c, handle) {
        return Ok(c.undefined());
    }
    if c.truthy_rooted(ip)? && blocked(c, state, BlockListOption::Send, ip, None)? {
        if let Some(callback) = callback {
            let error = ip_blocked(c, ip)?;
            next_tick(c, callback, &[error])?;
        }
        return Ok(c.undefined());
    }
    let request = send_request(c, list, address, port, callback)?;
    let count = get(c, list, "length")?;
    let wants = c.boolean(callback.is_some());
    let status = if c.truthy_rooted(port)? {
        call_method(c, handle, "send", &[request, list, count, port, ip, wants])?
    } else {
        call_method(c, handle, "send", &[request, list, count, wants])?
    };
    report_send_status(c, status, address, port, callback)?;
    Ok(c.undefined())
}

/// A failed lookup: the error goes to the send's callback, or is emitted on the socket.
fn report_lookup_error(
    c: &mut Context<'_>,
    socket: RootId,
    callback: Option<RootId>,
    error: RootId,
) -> Result<(), RootedError> {
    if let Some(callback) = callback {
        return next_tick(c, callback, &[error]);
    }
    let report = closure(
        c,
        crate::host::shared_vm::operation!("dgramEmitError"),
        &[socket, error],
    )?;
    next_tick(c, report, &[])
}

/// The `SendWrap` request a datagram is handed to the handle with: its list and destination
/// and, with a callback, the `afterSend` completion.
fn send_request(
    c: &mut Context<'_>,
    list: RootId,
    address: RootId,
    port: RootId,
    callback: Option<RootId>,
) -> Outcome {
    let binding = intrinsics(c)?.binding;
    let send_wrap = get(c, binding, "SendWrap")?;
    let request = c.construct_rooted(send_wrap, send_wrap, &[])?;
    put(c, request, "list", list)?;
    put(c, request, "address", address)?;
    put(c, request, "port", port)?;
    if let Some(callback) = callback {
        put(c, request, "callback", callback)?;
        let complete = c.host_function_named(
            crate::host::shared_vm::operation!("dgramAfterSend"),
            "afterSend",
        )?;
        put(c, request, "oncomplete", complete)?;
    }
    Ok(request)
}

/// The handle's send status: `1 + bytes` reports `(null, bytes)` to the callback, any other
/// nonzero status reports the port's error.
fn report_send_status(
    c: &mut Context<'_>,
    status: RootId,
    address: RootId,
    port: RootId,
    callback: Option<RootId>,
) -> Result<(), RootedError> {
    let Some(callback) = callback else {
        return Ok(());
    };
    let status_number = number_option(c, status).unwrap_or(0.0);
    if status_number >= 1.0 {
        let null = c.null();
        let sent = c.number(status_number - 1.0);
        next_tick(c, callback, &[null, sent])?;
    } else if status_number != 0.0 {
        let error = host_port_exception(c, status, "send", address, port)?;
        next_tick(c, callback, &[error])?;
    }
    Ok(())
}

pub(crate) fn emit_error(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let [socket, error] = captures(c)?;
    emit(c, socket, "error", &[error])?;
    Ok(c.undefined())
}

/// `afterSend(err, sent)` with the request as receiver.
pub(crate) fn after_send(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let (status, sent) = (arg(c, args, 0), arg(c, args, 1));
    let error = if c.truthy_rooted(status)? {
        let address = get(c, this, "address")?;
        let port = get(c, this, "port")?;
        host_port_exception(c, status, "send", address, port)?
    } else {
        c.null()
    };
    let callback = get(c, this, "callback")?;
    let undefined = c.undefined();
    c.call_rooted(callback, undefined, &[error, sent])
}
