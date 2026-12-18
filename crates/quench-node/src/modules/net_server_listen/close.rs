//! Closing a net.Server: the one-shot `close` observer, listener shutdown and the close callbacks.
use super::*;
use crate::host::shared_vm::operation;

pub(crate) fn close(
    context: &mut Context<'_>,
    server: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    advance(context, server)?;
    crate::modules::cluster::child::server_closed(context, server)?;
    close_observer(context, server, args)?;
    if !unregister_listener(context, server)? {
        queue_close_pending(context, server)?;
    }
    detach_handle(context, server)?;
    Ok(server)
}

/// Registers the caller's `close` callback as a one-shot observer of `server`.
fn close_observer(
    context: &mut Context<'_>,
    server: RootId,
    args: &[RootId],
) -> Result<(), RootedError> {
    let handle = get(context, server, "_handle")?;
    let active = context.truthy_rooted(handle)?;
    let Some(callback) = args
        .first()
        .copied()
        .filter(|root| context.is_callable_rooted(*root).unwrap_or(false))
    else {
        return Ok(());
    };
    let callback = if active {
        callback
    } else {
        context.host_constructor_named_with_data(
            operation!("netServerCloseCallback"),
            "close",
            callback,
        )?
    };
    once(context, server, "close", callback)
}

/// Marks the server's listener as closing and closes it; false when no live listener is registered.
fn unregister_listener(context: &mut Context<'_>, server: RootId) -> Result<bool, RootedError> {
    let Some(id) = crate::modules::net_shared_vm::optional_server_id(context, server)? else {
        return Ok(false);
    };
    let shared = node_state(context);
    let mut state = shared.borrow_mut();
    let Some(listener) = state.net.servers.get_mut(id).map(|server| {
        server.phase = crate::host::node_host::NetServerPhase::Closing;
        server.listener
    }) else {
        return Ok(false);
    };
    crate::modules::net_shared_vm::close_listener(&mut state.tcp, listener);
    Ok(true)
}

fn queue_close_pending(context: &mut Context<'_>, server: RootId) -> Result<(), RootedError> {
    let callback = context.host_function(operation!("netServerClosePending"))?;
    let undefined = context.undefined();
    crate::modules::shared_event_loop::queue_next_tick(context, callback, undefined, &[server])
}

/// Clears `server._handle` once the server has been closed.
fn detach_handle(context: &mut Context<'_>, server: RootId) -> Result<(), RootedError> {
    let null = context.null();
    context.assign_named_property_rooted(server, quench_runtime::static_name!("_handle"), null)?;
    Ok(())
}

pub(crate) fn close_pending(
    context: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let server = args[0];
    let drain = get(context, server, "_emitCloseIfDrained")?;
    if context.is_callable_rooted(drain)? {
        context.call_rooted(drain, server, &[])
    } else {
        emit(context, server, "close", &[])
    }
}

pub(crate) fn close_callback(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let callback = context.host_function_data()?;
    let error = context.error_rooted("Server is not running.")?;
    crate::modules::node_errors_shared_vm::decorate_error(
        context,
        error,
        crate::modules::codes::SERVER_NOT_RUNNING,
    )?;
    let undefined = context.undefined();
    context.call_rooted(callback, undefined, &[error])?;
    Ok(context.undefined())
}
