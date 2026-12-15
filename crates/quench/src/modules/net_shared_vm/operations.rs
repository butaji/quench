//! Guest-facing stream operations: write, end, destroy and server address.
use super::*;
use crate::modules::event_target_shared_vm::{install_members, Attrs, DataValue, Key, Member};

/// Argument slots of the stream operations: the callback of a write or destroy, the encoding
/// of a chunk, and the flag that says a chunk was already accounted.
const CALLBACK_SLOT: usize = 2;
const ENCODING_SLOT: usize = 2;
const ACCOUNTED_SLOT: usize = 3;

/// Count bytes at stream admission, once. The stream's existing private
/// accounted handoff prevents pending chunks from being counted again.
pub(crate) fn account_write_operation(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let undefined = context.undefined();
    if args.get(ACCOUNTED_SLOT).copied().is_some_and(|value| {
        context
            .rooted_value(value)
            .is_some_and(|value| value.as_bool() == Some(true))
    }) {
        return Ok(undefined);
    }
    let byte_length = context.host_function_data()?;
    account_write(
        context,
        byte_length,
        args[0],
        args.get(1).copied().unwrap_or(undefined),
        args.get(ENCODING_SLOT).copied().unwrap_or(undefined),
    )
}

pub(super) fn account_write(
    context: &mut NativeContext<'_>,
    byte_length: RootId,
    socket: RootId,
    chunk: RootId,
    encoding: RootId,
) -> Result<RootId, RootedError> {
    let undefined = context.undefined();

    let count = if context.string_text(chunk)?.is_some() {
        let length = context.call_rooted(byte_length, undefined, &[chunk, encoding])?;
        context
            .rooted_value(length)
            .and_then(|value| value.as_number())
            .unwrap_or_default()
    } else if context
        .rooted_value(chunk)
        .is_some_and(|value| value.is_null() || value.is_undefined())
    {
        0.0
    } else {
        let key = context.string_rooted("length");
        let length = context.get_property_rooted(chunk, key)?;
        context
            .rooted_value(length)
            .and_then(|value| value.as_number())
            .unwrap_or_default()
    };
    let key = context.string_rooted("bytesWritten");
    let old = context.get_property_rooted(socket, key)?;
    let old = context
        .rooted_value(old)
        .and_then(|value| value.as_number())
        .unwrap_or_default();
    let value = context.number(old + count);
    context.set_property_rooted(socket, key, value, socket)?;
    Ok(undefined)
}

pub(crate) fn end_stream(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let socket = args[0];
    let data = context.host_function_data()?;
    let key = context.string_rooted("0");
    let original = context.get_property_rooted(data, key)?;
    let key = context.string_rooted("_writableState");
    let state = context.get_property_rooted(socket, key)?;
    let key = context.string_rooted("ending");
    let ending = context.get_property_rooted(state, key)?;
    let key = context.string_rooted("destroyed");
    let destroyed = context.get_property_rooted(state, key)?;
    let accepted = !context.truthy_rooted(ending)? && !context.truthy_rooted(destroyed)?;
    let result = context.call_rooted(original, socket, &args[1..])?;
    if accepted {
        let key = context.string_rooted("errored");
        let error = context.get_property_rooted(state, key)?;
        if !context.truthy_rooted(error)? {
            let key = context.string_rooted("1");
            let byte_length = context.get_property_rooted(data, key)?;
            let missing = context.undefined();
            account_write(
                context,
                byte_length,
                socket,
                args.get(1).copied().unwrap_or(missing),
                args.get(ENCODING_SLOT).copied().unwrap_or(missing),
            )?;
        }
    }
    Ok(result)
}

pub(crate) fn write_operation(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let socket = args
        .first()
        .copied()
        .ok_or_else(|| RootedError::host("net.Socket.write requires a socket"))?;
    let id = socket_id(context, socket)?;
    let raw = is_raw_wrapped_socket(context, socket, id)?;
    let bytes = write_bytes(context, args.get(1).copied());
    let callback = args
        .get(CALLBACK_SLOT)
        .copied()
        .ok_or_else(|| RootedError::host("socket write callback is missing"))?;
    if !bytes.is_empty() {
        start_tls_for_write(context, socket)?;
    }
    queue_write_callback(context, id, callback)?;
    admit_write(context, id, bytes, raw)?;
    Ok(context.boolean(true))
}

/// A TLS session's first write starts its handshake (`tlsStartForWrite`).
fn start_tls_for_write(context: &mut NativeContext<'_>, socket: RootId) -> Result<(), RootedError> {
    crate::host::shared_vm::call_linked(
        context,
        crate::host::shared_vm::static_operation("tlsStartForWrite"),
        &[socket],
    )?;
    Ok(())
}

fn queue_write_callback(
    context: &mut NativeContext<'_>,
    id: u64,
    callback: RootId,
) -> Result<(), RootedError> {
    let state = node_state(context);
    if !state.borrow().net.sockets.contains_key(&id) {
        return Err(RootedError::host("socket is closed"));
    }
    let callback = context.retain(callback)?;
    state
        .borrow_mut()
        .net
        .sockets
        .get_mut(&id)
        .expect("checked live socket")
        .write_callbacks
        .push_back(callback);
    Ok(())
}

/// The transport owns accepted writes from admission onwards, so writeQueueSize excludes bytes
/// synchronously accepted by the OS. Connecting sockets keep their deferred submission path.
fn admit_write(
    context: &mut NativeContext<'_>,
    id: u64,
    bytes: Vec<u8>,
    raw: bool,
) -> Result<(), RootedError> {
    let state = node_state(context);
    if is_connected(&state.borrow().tcp, id) {
        write_with_completion(&mut state.borrow_mut().tcp, id, &bytes, raw)
            .map_err(RootedError::host)?;
    } else {
        node_host(context).net_pending_writes.push((id, bytes, raw));
    }
    Ok(())
}

/// The bytes of a write chunk: a view of its buffer, else its string form, else nothing.
fn write_bytes(context: &mut NativeContext<'_>, chunk: Option<RootId>) -> Vec<u8> {
    chunk
        .map(|value| {
            context
                .view_bytes_rooted(value)
                .unwrap_or_else(|| context.to_string(value).unwrap_or_default().into_bytes())
        })
        .unwrap_or_default()
}

pub(crate) fn end_operation(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let socket = args
        .first()
        .copied()
        .ok_or_else(|| RootedError::host("net.Socket.end requires a socket"))?;
    // A fresh Socket has no transport to shut down; the real Writable final
    // callback still completes its writable side.
    let key = context.string_rooted("__quenchNetSocketId");
    let id = context.get_property_rooted(socket, key)?;
    if context.rooted_value(id).is_some_and(Value::is_undefined) {
        return Ok(socket);
    }
    let id = socket_id(context, socket)?;
    let raw = is_raw_wrapped_socket(context, socket, id)?;
    node_host(context).net_pending_ends.push((id, raw));
    Ok(socket)
}

pub(crate) fn destroy_operation(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let socket = args
        .first()
        .copied()
        .ok_or_else(|| RootedError::host("net.Socket.destroy requires a socket"))?;
    let error = args.get(1).copied().unwrap_or_else(|| context.undefined());
    let had_error = context.truthy_rooted(error)?;
    let value = context.boolean(had_error);
    let key = context.host_function_data()?;
    install_members(
        context,
        socket,
        &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[value],
    )?;
    let callback = args
        .get(CALLBACK_SLOT)
        .copied()
        .ok_or_else(|| RootedError::host("socket destroy callback missing"))?;
    match socket_id(context, socket) {
        Ok(id) => destroy_connected(context, socket, id, error, callback),
        Err(_) => destroy_unbound(context, socket, error, callback),
    }
}

/// A Socket with no transport completes its destroy without touching the transport.
fn destroy_unbound(
    context: &mut NativeContext<'_>,
    socket: RootId,
    error: RootId,
    callback: RootId,
) -> Result<RootId, RootedError> {
    let undefined = context.undefined();
    context.call_rooted(callback, undefined, &[error])?;
    let callback = node_state(context)
        .borrow()
        .net
        .socket_close_completed
        .ok_or_else(|| RootedError::host("socket close callback missing"))?;
    let physical = context.boolean(false);
    crate::modules::shared_event_loop::queue_next_tick(
        context,
        callback,
        undefined,
        &[socket, physical],
    )?;
    crate::modules::net_server_admission::socket_destroyed(context, socket, None)?;
    Ok(socket)
}

/// Closes a Socket's transport, drops its queued writes and ends, and completes its destroy.
fn destroy_connected(
    context: &mut NativeContext<'_>,
    socket: RootId,
    id: u64,
    error: RootId,
    callback: RootId,
) -> Result<RootId, RootedError> {
    node_host(context)
        .net_pending_writes
        .retain(|(socket, _, _)| *socket != id);
    node_host(context)
        .net_pending_ends
        .retain(|(socket, _)| *socket != id);
    let state = node_state(context);
    let was_connected = is_connected(&state.borrow().tcp, id);
    let reset_key = context.string_rooted("resetAndClosing");
    let reset = context.get_property_rooted(socket, reset_key)?;
    if context.truthy_rooted(reset)? {
        reset_socket(&state.borrow().tcp, id)
            .map_err(|error| RootedError::host(error.to_string()))?;
    }
    close_socket(&mut state.borrow_mut().tcp, id);
    node_host(context)
        .net_pending_destroys
        .push((id, was_connected));
    let key = context.string_rooted("_handle");
    let null = context.null();
    context.set_property_rooted(socket, key, null, socket)?;
    let key = context.string_rooted("_sockname");
    context.set_property_rooted(socket, key, null, socket)?;
    let undefined = context.undefined();
    context.call_rooted(callback, undefined, &[error])?;
    crate::modules::net_server_admission::socket_destroyed(context, socket, Some(id))?;
    Ok(socket)
}

pub(crate) fn set_encoding_operation(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let socket = args
        .first()
        .copied()
        .ok_or_else(|| RootedError::host("net.Socket.setEncoding requires a socket"))?;
    // `net.Socket({ fd })` can adopt a native Pipe handle that is not one of
    // the TCP transports tracked by this facade. Readable.setEncoding still
    // performs its own decoding; only the native TCP read queue needs this
    // encoding hint for its byte accounting.
    let Ok(id) = socket_id(context, socket) else {
        return Ok(context.undefined());
    };
    let encoding = args
        .get(1)
        .copied()
        .map(|value| context.to_string(value))
        .transpose()?;
    if let Some(socket) = node_state(context).borrow_mut().net.sockets.get_mut(&id) {
        socket.encoding = encoding;
    }
    Ok(context.undefined())
}

pub(crate) fn server_address_operation(
    context: &mut NativeContext<'_>,
    server: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    if let Some(address) = crate::modules::cluster::child::server_address(context, server)? {
        return Ok(address);
    }
    let Some(id) = optional_server_id(context, server)? else {
        return Ok(context.null());
    };
    let shared = node_state(context);
    let local = listener_path(&shared.borrow().tcp, id).map(str::to_owned);
    if let Some(path) = local {
        return Ok(context.string_rooted(&path));
    }
    let address = address(&shared.borrow().tcp, id);
    let Some(address) = address else {
        return Ok(context.null());
    };
    let object = context.object_rooted()?;
    let address_value = context.string_rooted(&address.ip().to_string());
    let key = context.string_rooted("address");
    context.set_property_rooted(object, key, address_value, object)?;
    let family = context.string_rooted(if address.ip().is_ipv4() {
        "IPv4"
    } else {
        "IPv6"
    });
    let key = context.string_rooted("family");
    context.set_property_rooted(object, key, family, object)?;
    let port = context.number(address.port() as f64);
    let key = context.string_rooted("port");
    context.set_property_rooted(object, key, port, object)?;
    Ok(object)
}
