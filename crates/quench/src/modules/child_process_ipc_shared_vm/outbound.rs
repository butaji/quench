//! `ipcSend`: reads the message and any transferred handle, frames the message under the
//! channel's serialization, queues it, and reports whether the channel can take more writes.
use super::channel::IpcChannel;
use super::handles::{close_transferred_socket_handle, duplicate_native_handle};
use super::*;
use crate::modules::node_errors_shared_vm::ErrorClass;
use crate::modules::node_errors_shared_vm::throw_plain_coded;
use std::cell::RefCell;

// Node StreamBase::WriteString uses a 16 KiB stack buffer and reserves
// three UTF-8 bytes per UTF-16 code unit before attempting a synchronous write.
const IMMEDIATE_STRING_STORAGE_BYTES: usize = 16 * 1024;
const UTF8_BYTES_PER_UTF16_UNIT: usize = 3;

/// `send(message, handle, options, callback)`: the positions of its optional arguments. The
/// handle and callback positions are each taken by whichever of those values it is.
const HANDLE_ARG: usize = 1;
const OPTIONS_ARG: usize = 2;
const CALLBACK_ARG: usize = 3;

/// The callback `send` was given: the first callable among its handle and options
/// positions, else the callback position, which must itself be callable.
fn callback_argument(context: &mut NativeContext<'_>, args: &[RootId]) -> Option<RootId> {
    let callback = args
        .get(HANDLE_ARG)
        .copied()
        .filter(|value| context.is_callable_rooted(*value).unwrap_or(false))
        .or_else(|| {
            args.get(OPTIONS_ARG)
                .copied()
                .filter(|value| context.is_callable_rooted(*value).unwrap_or(false))
        })
        .or_else(|| args.get(CALLBACK_ARG).copied());
    callback.filter(|value| context.is_callable_rooted(*value).unwrap_or(false))
}

/// `send` on a closed channel reports `false`. The error reaches the callback on the next
/// tick or, without one, the target's `error` event.
fn report_closed(
    context: &mut NativeContext<'_>,
    target: RootId,
    callback: Option<RootId>,
) -> Result<RootId, RootedError> {
    let error = plain_coded(
        context,
        ErrorClass::Error,
        crate::modules::codes::IPC_CHANNEL_CLOSED,
        "Channel closed",
    )?;
    if let Some(callback) = callback {
        let undefined = context.undefined();
        crate::modules::shared_event_loop::queue_next_tick(context, callback, undefined, &[error])?;
    } else {
        let emit = context.host_function(crate::host::shared_vm::operation!("ipcEmit"))?;
        let event = context.string_rooted("error");
        let undefined = context.undefined();
        crate::modules::shared_event_loop::queue_next_tick(
            context,
            emit,
            undefined,
            &[target, event, error],
        )?;
    }
    Ok(context.boolean(false))
}

/// The `message` argument: present, and a string, object, number, boolean or null.
fn message_argument(
    context: &mut NativeContext<'_>,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let message = args.first().copied().unwrap_or_else(|| context.undefined());
    let value = context
        .rooted_value(message)
        .ok_or_else(|| RootedError::host("IPC message is missing"))?;
    if value.is_undefined() {
        return Err(throw_plain_coded(
            context,
            ErrorClass::TypeError,
            crate::modules::codes::MISSING_ARGS,
            "The \"message\" argument must be specified",
        ));
    }
    if !is_sendable(context, message, value)? {
        return Err(
            crate::modules::util_shared_vm::argument_type_error_with_expected(
                context,
                message,
                "message",
                "one of type string, object, number, or boolean",
            )?,
        );
    }
    Ok(message)
}

fn is_sendable(
    context: &mut NativeContext<'_>,
    message: RootId,
    value: Value,
) -> Result<bool, RootedError> {
    Ok(value.as_number().is_some()
        || value.as_bool().is_some()
        || value.is_null()
        || context.string_text(message)?.is_some()
        || context.is_object_rooted(message)? && !context.is_callable_rooted(message)?)
}

/// The descriptor of the handle `send` transfers, when a message names one. A handle that
/// cannot be sent is thrown.
#[cfg(unix)]
fn handle_argument(
    context: &mut NativeContext<'_>,
    args: &[RootId],
) -> Result<Option<OwnedFd>, RootedError> {
    let Some(handle) = args
        .get(HANDLE_ARG)
        .copied()
        .filter(|handle| context.truthy_rooted(*handle).unwrap_or(false))
        .filter(|handle| !context.is_callable_rooted(*handle).unwrap_or(false))
    else {
        return Ok(None);
    };
    let descriptor = crate::modules::net_shared_vm::ipc_socket_handle(context, handle)?
        .or(duplicate_native_handle(context, handle)?);
    if descriptor.is_none() {
        let error = plain_coded(
            context,
            ErrorClass::Error,
            crate::modules::codes::INVALID_HANDLE_TYPE,
            "This handle type cannot be sent",
        )?;
        return Err(context.throw(error));
    }
    Ok(descriptor)
}

/// Without unix descriptors, a handle `send` is given cannot be sent.
#[cfg(not(unix))]
fn reject_handle(context: &mut NativeContext<'_>, args: &[RootId]) -> Result<(), RootedError> {
    if let Some(handle) = args.get(HANDLE_ARG).copied() {
        if context.truthy_rooted(handle)? && !context.is_callable_rooted(handle)? {
            let error = plain_coded(
                context,
                ErrorClass::Error,
                crate::modules::codes::INVALID_HANDLE_TYPE,
                "This handle type cannot be sent",
            )?;
            return Err(context.throw(error));
        }
    }
    Ok(())
}

/// The message's wire bytes under the channel's serialization, and whether its write is
/// attempted synchronously straight away.
fn encode_message(
    context: &mut NativeContext<'_>,
    shared: &RefCell<SharedNodeState>,
    serialization: Serialization,
    message: RootId,
    handle_prefix: &[u8],
) -> Result<(Vec<u8>, bool), RootedError> {
    match serialization {
        Serialization::Json => encode_json(context, shared, message, handle_prefix),
        // Buffer writes always attempt a synchronous write first.
        Serialization::Advanced => Ok((
            crate::modules::ipc_serdes_shared_vm::serialize(context, message)?,
            true,
        )),
    }
}

/// A JSON frame: the handle prefix, the message's text and the frame delimiter.
fn encode_json(
    context: &mut NativeContext<'_>,
    shared: &RefCell<SharedNodeState>,
    message: RootId,
    handle_prefix: &[u8],
) -> Result<(Vec<u8>, bool), RootedError> {
    let stringify = shared
        .borrow()
        .process
        .ipc
        .stringify
        .ok_or_else(|| RootedError::host("IPC JSON serializer is missing"))?;
    let undefined = context.undefined();
    let serialized = context.call_rooted(stringify, undefined, &[message])?;
    let text = context.to_string(serialized)?;
    let immediate = (text.encode_utf16().count() + 1).saturating_mul(UTF8_BYTES_PER_UTF16_UNIT)
        <= IMMEDIATE_STRING_STORAGE_BYTES;
    let mut bytes = Vec::new();
    bytes.extend_from_slice(handle_prefix);
    bytes.extend_from_slice(text.as_bytes());
    bytes.push(JSON_FRAME_DELIMITER);
    Ok((bytes, immediate))
}

/// The mark a JSON frame prefixes when a handle rides with it. An advanced frame's descriptor
/// is its own mark.
#[cfg(unix)]
fn handle_prefix(transferred: bool) -> &'static [u8] {
    if transferred {
        HANDLE_FRAME_PREFIX
    } else {
        &[]
    }
}

/// The handle `send` closes once its frame is written, unless `options.keepOpen` keeps it
/// open.
#[cfg(unix)]
fn close_after_send_handle(
    context: &mut NativeContext<'_>,
    args: &[RootId],
    transferred: bool,
) -> Result<Option<RootId>, RootedError> {
    if !transferred {
        return Ok(None);
    }
    let options = args.get(OPTIONS_ARG).copied();
    let keep_open = if let Some(options) =
        options.filter(|options| context.is_object_rooted(*options).unwrap_or(false))
    {
        let key = context.string_rooted("keepOpen");
        let value = context.get_property_rooted(options, key)?;
        context.truthy_rooted(value)?
    } else {
        false
    };
    if keep_open {
        return Ok(None);
    }
    args.get(HANDLE_ARG)
        .copied()
        .map(|handle| context.retain(handle))
        .transpose()
}

/// Closes each transferred handle whose frame was sent, and releases every handle root.
#[cfg(unix)]
fn settle_close_handles(
    context: &mut NativeContext<'_>,
    close_handles: Vec<(RootId, bool)>,
) -> Result<(), RootedError> {
    for (handle, sent) in close_handles {
        let closed = if sent {
            close_transferred_socket_handle(context, handle)
        } else {
            Ok(())
        };
        context.release_root(handle);
        closed?;
    }
    Ok(())
}

/// Queues each completed write's callback on the next tick, then releases its root.
fn queue_completions(
    context: &mut NativeContext<'_>,
    callbacks: Vec<(RootId, bool)>,
) -> Result<(), RootedError> {
    for (callback, failed) in callbacks {
        let complete = context.host_function(crate::host::shared_vm::operation!("ipcComplete"))?;
        let undefined = context.undefined();
        let failed = context.boolean(failed);
        crate::modules::shared_event_loop::queue_next_tick(
            context,
            complete,
            undefined,
            &[callback, failed],
        )?;
        context.release_root(callback);
    }
    Ok(())
}

/// Queues an encoded frame on the channel, flushes what the socket takes and settles what
/// completed. Returns whether the channel can take more writes.
fn queue_frame(
    context: &mut NativeContext<'_>,
    shared: &RefCell<SharedNodeState>,
    owner: u64,
    (bytes, immediate): (Vec<u8>, bool),
    callback: Option<RootId>,
    #[cfg(unix)] handle: Option<OwnedFd>,
    #[cfg(unix)] close_after_send: Option<RootId>,
) -> Result<bool, RootedError> {
    let callback = callback
        .map(|callback| context.retain(callback))
        .transpose()?;
    let (accepted, callbacks, close_handles) = {
        let mut state = shared.borrow_mut();
        let channel: &mut IpcChannel = channel(&mut state, owner)
            .ok_or_else(|| RootedError::host("IPC channel disappeared"))?;
        let immediate = immediate && channel.writes.is_empty() && channel.completed.is_empty();
        channel.enqueue(
            bytes,
            callback,
            #[cfg(unix)]
            handle,
            #[cfg(unix)]
            close_after_send,
        );
        let (callbacks, close_handles) = channel.flush();
        let callbacks = if immediate {
            callbacks
        } else {
            channel.completed.extend(callbacks);
            Vec::new()
        };
        (channel.below_high_water_mark(), callbacks, close_handles)
    };
    settle_completions(context, callbacks, close_handles)?;
    Ok(accepted)
}

/// Settles what a flush completed: sent handles close, then callbacks run on the next tick.
fn settle_completions(
    context: &mut NativeContext<'_>,
    callbacks: Vec<(RootId, bool)>,
    close_handles: Vec<(RootId, bool)>,
) -> Result<(), RootedError> {
    #[cfg(unix)]
    settle_close_handles(context, close_handles)?;
    #[cfg(not(unix))]
    drop(close_handles);
    queue_completions(context, callbacks)
}

pub(crate) fn send(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let (owner, target) = owner(context)?;
    let callback = callback_argument(context, args);
    let state = node_state(context);
    if !channel(&mut state.borrow_mut(), owner).is_some_and(|channel| channel.connected()) {
        return report_closed(context, target, callback);
    }
    let message = message_argument(context, args)?;
    #[cfg(unix)]
    let handle = handle_argument(context, args)?;
    #[cfg(not(unix))]
    reject_handle(context, args)?;
    let serialization = channel(&mut state.borrow_mut(), owner)
        .map_or(Serialization::Json, |channel| channel.serialization);
    #[cfg(unix)]
    let handle_prefix = handle_prefix(handle.is_some());
    #[cfg(not(unix))]
    let handle_prefix: &[u8] = &[];
    let encoded = encode_message(context, &state, serialization, message, handle_prefix)?;
    // Node closes a sent handle once its frame is written unless `options.keepOpen`.
    #[cfg(unix)]
    let close_after_send = close_after_send_handle(context, args, handle.is_some())?;
    let accepted = queue_frame(
        context,
        &state,
        owner,
        encoded,
        callback,
        #[cfg(unix)]
        handle,
        #[cfg(unix)]
        close_after_send,
    )?;
    Ok(context.boolean(accepted))
}
