//! Message delivery to the guest: `ipcDecode` turns a received payload into the message and
//! its handle, and `ipcEmit`, `ipcComplete` and listener counting reach the channel's target.
use super::*;
use crate::modules::node_errors_shared_vm::ErrorClass;
use std::cell::RefCell;

const INTERNAL_MESSAGE_PREFIX: &str = "NODE_";

pub(crate) fn decode(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let target = args
        .first()
        .copied()
        .ok_or_else(|| RootedError::host("IPC decode target missing"))?;
    let state = node_state(context);
    let received = state
        .borrow_mut()
        .process
        .ipc
        .received
        .pop_front()
        .ok_or_else(|| RootedError::host("IPC decode frame missing"))?;
    let undefined = context.undefined();
    let message = decode_payload(context, &state, &received, undefined)?;
    let has_handle = received.carries_handle;
    #[cfg(unix)]
    let handle = imported_handle(context, received)?;
    #[cfg(not(unix))]
    let handle: Option<RootId> = None;
    let event = message_event(context, message, has_handle)?;
    let event = context.string_rooted(event);
    match handle {
        Some(handle) => emit(context, undefined, &[target, event, message, handle]),
        None => emit(context, undefined, &[target, event, message]),
    }
}

/// The received payload as a guest value: the parsed JSON text, or the advanced
/// deserialization.
fn decode_payload(
    context: &mut NativeContext<'_>,
    state: &RefCell<SharedNodeState>,
    received: &ReceivedMessage,
    undefined: RootId,
) -> Result<RootId, RootedError> {
    Ok(match received.serialization {
        Serialization::Json => {
            let parse = state
                .borrow()
                .process
                .ipc
                .parse
                .ok_or_else(|| RootedError::host("IPC JSON parser missing"))?;
            let text = context.string_rooted(&String::from_utf8_lossy(&received.bytes));
            context.call_rooted(parse, undefined, &[text])?
        }
        Serialization::Advanced => {
            let payload = crate::modules::buffer_shared_vm::from_bytes(context, &received.bytes)?;
            crate::modules::ipc_serdes_shared_vm::deserialize(context, payload)?
        }
    })
}

/// The handle a frame carried, imported as the native TCP handle it names.
#[cfg(unix)]
fn imported_handle(
    context: &mut NativeContext<'_>,
    received: ReceivedMessage,
) -> Result<Option<RootId>, RootedError> {
    if !received.carries_handle {
        return Ok(None);
    }
    let descriptor = received
        .descriptor
        .ok_or_else(|| RootedError::host("IPC socket descriptor is missing"))?;
    // Node's internal child-process handle conversions expect the
    // transferred native TCP handle: net.Server adopts it with listen(),
    // while net.Socket wraps it in a public Socket. Keep the descriptor's
    // listener/stream kind and TCP identity when importing it.
    Ok(Some(crate::modules::tcp_binding::from_owned_descriptor(
        context, descriptor,
    )?))
}

/// The event a decoded message is emitted as: `internalMessage` for a `NODE_` command or a
/// frame that carried a handle, else `message`.
fn message_event(
    context: &mut NativeContext<'_>,
    message: RootId,
    has_handle: bool,
) -> Result<&'static str, RootedError> {
    let mut event = "message";
    if context.is_object_rooted(message)? {
        let key = context.string_rooted("cmd");
        let command = context.get_property_rooted(message, key)?;
        if context.string_text(command)?.is_some_and(|command| {
            command.starts_with(INTERNAL_MESSAGE_PREFIX)
                && command.len() > INTERNAL_MESSAGE_PREFIX.len()
        }) {
            event = "internalMessage";
        }
    }
    // Node's internal handle conversion creates the public Server or Socket
    // from the native TCP handle and updates the associated connection state.
    if has_handle {
        event = "internalMessage";
    }
    Ok(event)
}

pub(crate) fn emit(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let target = args
        .first()
        .copied()
        .ok_or_else(|| RootedError::host("IPC emission target missing"))?;
    let key = context.string_rooted("emit");
    let emit = context.get_property_rooted(target, key)?;
    context.call_rooted(emit, target, &args[1..])
}

pub(crate) fn complete(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let callback = args
        .first()
        .copied()
        .ok_or_else(|| RootedError::host("IPC completion callback missing"))?;
    let failed = args
        .get(1)
        .copied()
        .is_some_and(|value| context.truthy_rooted(value).unwrap_or(false));
    let error = if failed {
        plain_coded(
            context,
            ErrorClass::Error,
            crate::modules::codes::IPC_CHANNEL_CLOSED,
            "Channel closed",
        )?
    } else {
        context.null()
    };
    let undefined = context.undefined();
    context.call_rooted(callback, undefined, &[error])
}

pub(crate) fn listener_reference(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let name = args.first().copied().unwrap_or_else(|| context.undefined());
    if context
        .string_text(name)?
        .is_some_and(|name| matches!(name.as_str(), "message" | "disconnect"))
    {
        let data = context.host_function_data()?;
        let control = get(context, data, "0")?;
        let add = get(context, data, "1")?;
        let name = if context.truthy_rooted(add)? {
            "refCounted"
        } else {
            "unrefCounted"
        };
        let method = get(context, control, name)?;
        context.call_rooted(method, control, &[])?;
    }
    Ok(context.undefined())
}
