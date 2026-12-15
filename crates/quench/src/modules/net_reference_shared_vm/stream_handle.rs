//! Close and read lifecycle operations of net endpoint handles.
use super::tcp_options::{option_result, tcp_option_owner};
use super::*;

pub(crate) fn close(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let (id, _, _) = owner(context, receiver)?;
    let shared = node_state(context);
    if !crate::modules::net_shared_vm::socket_is_open(&shared.borrow().tcp, id) {
        return Ok(context.undefined());
    }
    store_onclose(context, receiver, args)?;
    let handle = context.retain(receiver)?;
    shared
        .borrow_mut()
        .net
        .handle_close_callbacks
        .insert(id, handle);
    crate::modules::stream_binding::release_reader(context, id);
    crate::modules::net_shared_vm::close_socket(&mut shared.borrow_mut().tcp, id);
    Ok(context.undefined())
}

/// Stores the close callback as `owner`'s onclose property and returns the (lazily made) key.
pub(crate) fn store_onclose(
    context: &mut NativeContext<'_>,
    owner: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let shared = node_state(context);
    let cached = shared.borrow().net.handle_onclose_symbol;
    let key = match cached {
        Some(symbol) => symbol,
        None => {
            let symbol = context.symbol_rooted(Some("handle_onclose"));
            let retained = context.retain(symbol)?;
            shared.borrow_mut().net.handle_onclose_symbol = Some(retained);
            symbol
        }
    };
    if let Some(callback) = args.first().copied() {
        if context.is_callable_rooted(callback)? {
            context.set_property_rooted(owner, key, callback, owner)?;
        }
    }
    Ok(key)
}

/// Resolve the original mutable callback only after physical close completes.
pub(crate) fn close_complete(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let key = node_state(context)
        .borrow()
        .net
        .handle_onclose_symbol
        .ok_or_else(|| RootedError::host("close callback key missing"))?;
    let id = handle_id(context, receiver)?;
    let result = (|| {
        if context.has_property_rooted(receiver, key)? {
            let callback = context.get_property_rooted(receiver, key)?;
            if context.is_callable_rooted(callback)? {
                return context.call_rooted(callback, receiver, &[]);
            }
        }
        Ok(context.undefined())
    })();
    crate::modules::stream_binding::release_reader(context, id);
    let socket = node_state(context).borrow_mut().net.sockets.remove(&id);
    if let Some(socket) = socket {
        context.release_root(socket.root);
    }
    result
}

pub(crate) fn read_start(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let Some(id) = tcp_option_owner(context, receiver)? else {
        return Ok(context.number(-f64::from(libc::EBADF)));
    };
    let shared = node_state(context);
    let result = crate::modules::net_shared_vm::start_read(&mut shared.borrow_mut().tcp, id);
    if result.is_ok() {
        crate::modules::stream_binding::retain_reader(context, id, receiver)?;
    }
    Ok(option_result(context, result))
}
pub(crate) fn read_stop(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let Some(id) = tcp_option_owner(context, receiver)? else {
        return Ok(context.number(-f64::from(libc::EBADF)));
    };
    crate::modules::net_shared_vm::stop_read(&mut node_state(context).borrow_mut().tcp, id);
    crate::modules::stream_binding::release_reader(context, id);
    Ok(context.number(0.0))
}

pub(crate) fn has_pending_read(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let pending = tcp_option_owner(context, receiver)?.is_some_and(|id| {
        crate::modules::net_shared_vm::socket_has_pending_read(
            &node_state(context).borrow().tcp,
            id,
        )
    });
    Ok(context.boolean(pending))
}
