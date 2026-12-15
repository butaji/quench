//! Delivery of connections, data and end-of-stream to the guest.
use super::*;
use crate::modules::node_errors_shared_vm::ErrorClass;

/// Argument slots of the queued deliveries, named by what each one carries.
const CALLBACK_ARGS_FROM: usize = 2;
const RECEIVED_BYTES_SLOT: usize = 2;
const DATA_CALLBACK_ARGS_FROM: usize = 3;
const END_LISTENER_SLOT: usize = 2;
const WRITE_CALLBACK_SLOT: usize = 2;
const WRITE_FALLBACK_SLOT: usize = 3;

pub(crate) fn release_delivery(transport: &mut Transport, id: u64) {
    if let Some(socket) = transport.sockets.get_mut(&id) {
        socket.delivery = DeliveryPhase::Delivered;
    }
}
pub(crate) fn deliver_eof(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    context.call_rooted(args[0], receiver, &args[1..])?;
    let key = context.string_rooted("read");
    let read = context.get_property_rooted(receiver, key)?;
    let zero = context.number(0.0);
    context.call_rooted(read, receiver, &[zero])
}
pub(crate) fn deliver_data(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let socket = context
        .rooted_value(args[1])
        .and_then(|value| value.as_number())
        .ok_or_else(|| RootedError::host("queued socket input owner is unavailable"))?
        as u64;
    let result = (|| {
        let guard_key = context.string_rooted("__quenchHttpFreeSocketGuard");
        let guard = context.get_property_rooted(receiver, guard_key)?;
        if context.is_callable_rooted(guard)? {
            context.call_rooted(guard, receiver, &[])?;
            return Ok(context.undefined());
        }
        let key = context.string_rooted("bytesRead");
        let previous = context.get_property_rooted(receiver, key)?;
        let count = context.arithmetic_rooted(
            quench_runtime::NativeArithmetic::Add,
            previous,
            args[RECEIVED_BYTES_SLOT],
        )?;
        context.set_property_rooted(receiver, key, count, receiver)?;
        let key = context.string_rooted("_quenchResetTimeout");
        let reset = context.get_property_rooted(receiver, key)?;
        context.call_rooted(reset, receiver, &[])?;
        let result = context.call_rooted(args[0], receiver, &args[DATA_CALLBACK_ARGS_FROM..])?;
        crate::modules::net_socket_read::delivered(context, receiver, result)?;
        Ok(result)
    })();
    release_delivery(&mut node_state(context).borrow_mut().tcp, socket);
    result
}
pub(crate) enum ConnectionDelivery {
    Accepted,
    Connected,
}
pub(crate) fn deliver_connect(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    complete_connection_delivery(context, receiver, args, ConnectionDelivery::Connected)
}

pub(crate) fn deliver_connection(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    complete_connection_delivery(context, receiver, args, ConnectionDelivery::Accepted)
}

pub(super) fn complete_connection_delivery(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    args: &[RootId],
    delivery: ConnectionDelivery,
) -> Result<RootId, RootedError> {
    let callback = args[0];
    let socket = context
        .rooted_value(args[1])
        .and_then(|value| value.as_number())
        .ok_or_else(|| RootedError::host("queued socket owner is unavailable"))?
        as u64;
    {
        let shared = node_state(context);
        if let Some(socket) = shared.borrow_mut().tcp.sockets.get_mut(&socket) {
            socket.delivery = DeliveryPhase::DeliveringConnection;
        };
    }
    let result = (|| {
        if matches!(delivery, ConnectionDelivery::Connected) {
            crate::modules::net_socket_options::apply_connected(context, receiver)?;
        }
        let result = context.call_rooted(callback, receiver, &args[CALLBACK_ARGS_FROM..])?;
        if matches!(delivery, ConnectionDelivery::Connected) {
            crate::modules::net_socket_read::connected(context, receiver)?;
        }
        Ok(result)
    })();
    let shared = node_state(context);
    {
        let mut state = shared.borrow_mut();
        release_delivery(&mut state.tcp, socket);
    }
    result
}

pub(crate) fn readable_end(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let socket = args[0];
    let key = context.string_rooted("allowHalfOpen");
    let allow = context.get_property_rooted(socket, key)?;
    if !context.truthy_rooted(allow)? {
        let replacement = context.host_function_data()?;
        let key = context.string_rooted("write");
        context.set_property_rooted(socket, key, replacement, socket)?;
    }
    Ok(context.undefined())
}

pub(crate) fn write_after_fin(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let socket = args[0];
    let key = context.string_rooted("writableEnded");
    let ended = context.get_property_rooted(socket, key)?;
    if !context.truthy_rooted(ended)? {
        let duplex = context.host_function_data()?;
        let key = context.string_rooted("prototype");
        let prototype = context.get_property_rooted(duplex, key)?;
        let key = context.string_rooted("write");
        let original = context.get_property_rooted(prototype, key)?;
        return context.call_rooted(original, socket, &args[1..]);
    }
    let callback = if context.is_callable_rooted(args[WRITE_CALLBACK_SLOT])? {
        args[WRITE_CALLBACK_SLOT]
    } else {
        args[WRITE_FALLBACK_SLOT]
    };
    let error = plain_text_coded(
        context,
        ErrorClass::Error,
        "EPIPE",
        "This socket has been ended by the other party",
    )?;
    if context.is_callable_rooted(callback)? {
        let receiver = context.undefined();
        crate::modules::shared_event_loop::queue_next_tick(context, callback, receiver, &[error])?;
    }
    let key = context.string_rooted("destroy");
    let destroy = context.get_property_rooted(socket, key)?;
    context.call_rooted(destroy, socket, &[error])?;
    Ok(context.boolean(false))
}

pub(crate) fn initialize_end(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let socket = args[0];
    let key = context.string_rooted("allowHalfOpen");
    let allow = context.get_property_rooted(args[1], key)?;
    let allow = context.truthy_rooted(allow)?;
    let allow = context.boolean(allow);
    context.set_property_rooted(socket, key, allow, socket)?;
    let key = context.string_rooted("on");
    let on = context.get_property_rooted(socket, key)?;
    let event = context.string_rooted("end");
    context.call_rooted(on, socket, &[event, args[END_LISTENER_SLOT]])?;
    Ok(context.undefined())
}

pub(crate) fn initialize_server_emitter(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let emitter = context.host_function_data()?;
    context.call_rooted(emitter, args[0], &[])
}

/// The accepted wrapper becomes observable when its original connection
/// callback begins. Read delivery stays blocked until that callback completes.
pub(crate) fn connection_delivery_started(transport: &Transport, id: u64) -> bool {
    transport
        .sockets
        .get(&id)
        .is_none_or(|socket| !matches!(socket.delivery, DeliveryPhase::Pending))
}
