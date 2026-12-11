//! Public net reference requests project onto the owning transport endpoint.
use crate::host::NodeHost;
use crate::modules::js::{get, node_state, set};
use quench_runtime::{NativeContext, RootId, RootedError};

#[path = "net_reference_shared_vm/handle_methods.rs"]
mod handle_methods;
#[path = "net_reference_shared_vm/stream_handle.rs"]
mod stream_handle;
#[path = "net_reference_shared_vm/tcp_options.rs"]
mod tcp_options;

pub(crate) use stream_handle::{
    close, close_complete, has_pending_read, onclose_symbol, read_start, read_stop,
};
pub(crate) use tcp_options::{
    get_peer_name, get_sock_name, get_type_of_service, set_keep_alive, set_no_delay,
    set_type_of_service,
};

pub(crate) fn reference_server(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let server = args[0];
    let referenced = context.truthy_rooted(args[1])?;
    let unref = context.boolean(!referenced);
    set(context, server, "_unref", unref)?;
    let handle = get(context, server, "_handle")?;
    if context.truthy_rooted(handle)? {
        // The public guard and call each read the handle, as Node does.
        let handle = get(context, server, "_handle")?;
        let method = get(context, handle, if referenced { "ref" } else { "unref" })?;
        context.call_rooted(method, handle, &[])?;
    }
    Ok(server)
}
#[derive(Clone, Copy)]
pub(crate) enum EndpointKind {
    Listener,
    Socket,
}

pub(crate) fn install(
    context: &mut NativeContext<'_>,
    id: u64,
    server: RootId,
) -> Result<(), RootedError> {
    let unref = get(context, server, "_unref")?;
    let referenced = !context.truthy_rooted(unref)?;
    super::net_shared_vm::listener_reference(
        &mut node_state(context).borrow_mut().tcp,
        id,
        referenced,
    );
    install_handle(context, id, server, EndpointKind::Listener)
}
pub(crate) fn install_socket_handle(
    context: &mut NativeContext<'_>,
    id: u64,
    socket: RootId,
) -> Result<(), RootedError> {
    install_handle(context, id, socket, EndpointKind::Socket)
}
fn install_handle(
    context: &mut NativeContext<'_>,
    id: u64,
    object: RootId,
    kind: EndpointKind,
) -> Result<(), RootedError> {
    let handle = create_handle(context, id, kind, Some(object))?;
    // Public net sockets are backed directly by Quench's TCP transport rather
    // than a tcp_wrap constructor. Give the first TCP handle for an endpoint
    // the same AsyncWrap identity so socket callbacks inherit ALS state and
    // expose a stable getAsyncId() value. Accepted handles that already got
    // initialized with their listener trigger keep that original resource.
    if matches!(kind, EndpointKind::Socket)
        && super::net_shared_vm::socket_is_tcp(&node_state(context).borrow().tcp, id)
        && super::native_async_wrap::tcp_resource(&node_state(context), id).is_none()
    {
        super::native_async_wrap::initialize_tcp(context, handle, id, false)?;
    }
    set(context, object, "_handle", handle)
}

/// An accepted native endpoint has no Socket owner until admission succeeds.
pub(crate) fn create_socket_handle(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let id = context
        .rooted_value(args[0])
        .and_then(|value| value.as_number())
        .ok_or_else(|| RootedError::host("accepted endpoint missing"))? as u64;
    let parent = if let Some(parent) = args.get(1) {
        super::native_async_wrap::view(context, *parent)?
    } else {
        super::native_async_wrap::View::NotNative
    };
    let shared = node_state(context);
    let _trigger = if let super::native_async_wrap::View::Active(parent) = parent {
        Some(super::async_hooks_shared_vm::enter_default_trigger(
            &shared,
            parent.id as f64,
        ))
    } else {
        None
    };
    let handle = create_handle(context, id, EndpointKind::Socket, None)?;
    if _trigger.is_some() {
        super::native_async_wrap::initialize_tcp(context, handle, id, false)?;
    }
    Ok(handle)
}

fn create_handle(
    context: &mut NativeContext<'_>,
    id: u64,
    kind: EndpointKind,
    object: Option<RootId>,
) -> Result<RootId, RootedError> {
    let is_socket = context.boolean(matches!(kind, EndpointKind::Socket));
    let handle = match reusable_handle(context, kind, object)? {
        Some(handle) => handle,
        None => context.object_rooted()?,
    };
    if let Some(object) = object {
        let owner_key = owner_symbol(context)?;
        context.set_property_rooted(handle, owner_key, object, handle)?;
    }
    let id_root = context.number(id as f64);
    if matches!(kind, EndpointKind::Socket) {
        sync_socket_reading(context, handle, id)?;
    }
    register_identity(context, handle, id)?;
    attach_tcp_prototype(context, handle, kind, id)?;
    let data = context.array_rooted(&[id_root, handle, is_socket])?;
    handle_methods::install_has_ref(context, handle, data)?;
    if matches!(kind, EndpointKind::Socket) {
        handle_methods::install_socket_methods(context, handle, data, id)?;
    }
    if matches!(kind, EndpointKind::Listener) {
        let method = on_connection(context)?;
        set(context, handle, "onconnection", method)?;
    }
    Ok(handle)
}

/// Only a TLS session reuses a socket's handle: its operation is named unmarked, and the
/// session's registration marks it (`shared_vm::call_linked`).
fn reusable_handle(
    context: &mut NativeContext<'_>,
    kind: EndpointKind,
    object: Option<RootId>,
) -> Result<Option<RootId>, RootedError> {
    let (EndpointKind::Socket, Some(object)) = (kind, object) else {
        return Ok(None);
    };
    let reusable = crate::host::shared_vm::static_operation("tlsReusableHandle");
    Ok(
        crate::host::shared_vm::call_linked(context, reusable, &[object])?.filter(|&handle| {
            !context
                .rooted_value(handle)
                .is_some_and(|value| value.is_undefined())
        }),
    )
}

fn sync_socket_reading(
    context: &mut NativeContext<'_>,
    handle: RootId,
    id: u64,
) -> Result<(), RootedError> {
    let shared = node_state(context);
    let first_handle = !shared
        .borrow()
        .net
        .handle_identities
        .iter()
        .any(|(_, existing)| *existing == id);
    if first_handle {
        super::net_shared_vm::stop_read(&mut shared.borrow_mut().tcp, id);
        return Ok(());
    }
    // A TLS wrapper inherits its original endpoint's existing request.
    let active = super::net_shared_vm::read_active(&shared.borrow().tcp, id);
    let reading = context.boolean(active);
    set(context, handle, "reading", reading)
}

fn attach_tcp_prototype(
    context: &mut NativeContext<'_>,
    handle: RootId,
    kind: EndpointKind,
    id: u64,
) -> Result<(), RootedError> {
    let tcp_listener = matches!(kind, EndpointKind::Listener)
        && super::net_shared_vm::listener_is_tcp(&node_state(context).borrow().tcp, id);
    if tcp_listener
        || (matches!(kind, EndpointKind::Socket)
            && super::net_shared_vm::socket_is_tcp(&node_state(context).borrow().tcp, id))
    {
        let prototype = super::tcp_binding::prototype(context)?;
        context.set_prototype_rooted(handle, prototype)?;
    }
    Ok(())
}

fn owner(
    context: &mut NativeContext<'_>,
    receiver: RootId,
) -> Result<(u64, RootId, EndpointKind), RootedError> {
    let data = context.host_function_data()?;
    let handle = get(context, data, "1")?;
    if !context.strict_equal_rooted(receiver, handle)? {
        let error = context.type_error_rooted("Illegal invocation")?;
        return Err(context.throw(error));
    }
    let id = get(context, data, "0")?;
    let id = context
        .rooted_value(id)
        .and_then(|value| value.as_number())
        .ok_or_else(|| RootedError::host("listener owner missing"))? as u64;
    let socket = get(context, data, "2")?;
    let kind = if context.truthy_rooted(socket)? {
        EndpointKind::Socket
    } else {
        EndpointKind::Listener
    };
    Ok((id, data, kind))
}
pub(crate) fn handle_has_ref(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let (id, _, kind) = owner(context, receiver)?;
    let state = node_state(context);
    let value = match kind {
        EndpointKind::Listener => super::net_shared_vm::listener_has_ref(&state.borrow().tcp, id),
        EndpointKind::Socket => {
            Some(super::net_shared_vm::socket_has_ref(&state.borrow().tcp, id).unwrap_or(false))
        }
    };
    Ok(match value {
        Some(value) => context.boolean(value),
        None => context.undefined(),
    })
}

pub(crate) fn reference_socket(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let socket = args[0];
    let referenced = context.truthy_rooted(args[1])?;
    let name = if referenced { "ref" } else { "unref" };
    let handle = get(context, socket, "_handle")?;
    if !context.truthy_rooted(handle)? {
        let once = get(context, socket, "once")?;
        let method = get(context, socket, name)?;
        let event = context.string_rooted("connect");
        context.call_rooted(once, socket, &[event, method])?;
        return Ok(socket);
    }
    let handle = get(context, socket, "_handle")?;
    let method = get(context, handle, name)?;
    if context.is_callable_rooted(method)? {
        let handle = get(context, socket, "_handle")?;
        let method = get(context, handle, name)?;
        context.call_rooted(method, handle, &[])?;
    }
    Ok(socket)
}

/// Stream timeouts observe activity without independently keeping a socket alive.
pub(crate) fn unref_timeout(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let timer = args
        .first()
        .copied()
        .ok_or_else(|| RootedError::host("socket timeout missing"))?;
    super::timers_shared_vm::timer_unref(context, timer, &[])
}

pub(crate) fn owner_symbol(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    let shared = node_state(context);
    let existing = shared.borrow().net.handle_owner_symbol;
    if let Some(symbol) = existing {
        return Ok(symbol);
    }
    let symbol = context.symbol_rooted(Some("owner_symbol"));
    let retained = context.retain(symbol)?;
    shared.borrow_mut().net.handle_owner_symbol = Some(retained);
    Ok(symbol)
}

pub(crate) fn register_identity(
    context: &mut NativeContext<'_>,
    handle: RootId,
    id: u64,
) -> Result<(), RootedError> {
    let shared = node_state(context);
    let entries = std::mem::take(&mut shared.borrow_mut().net.handle_identities);
    let mut live = Vec::with_capacity(entries.len() + 1);
    for (identity, id) in entries {
        if context.resolve_host_weak_root(identity).is_some() {
            live.push((identity, id));
        } else {
            context.release_host_weak_root(identity);
        }
    }
    live.push((context.host_weak_root(handle)?, id));
    shared.borrow_mut().net.handle_identities = live;
    Ok(())
}

pub(crate) fn optional_handle_id(
    context: &mut NativeContext<'_>,
    handle: RootId,
) -> Result<Option<u64>, RootedError> {
    let entries = node_state(context).borrow().net.handle_identities.clone();
    for (identity, id) in entries {
        if let Some(original) = context.resolve_host_weak_root(identity) {
            if context.strict_equal_rooted(original, handle)? {
                return Ok(Some(id));
            }
        }
    }
    Ok(None)
}
pub(crate) fn handle_id(
    context: &mut NativeContext<'_>,
    handle: RootId,
) -> Result<u64, RootedError> {
    optional_handle_id(context, handle)?
        .ok_or_else(|| RootedError::host("native endpoint identity missing"))
}

fn on_connection(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    let shared = node_state(context);
    if let Some(callback) = shared.borrow().net.server_on_connection {
        return Ok(callback);
    }
    let operation =
        context.host_function(crate::host::shared_vm::operation!("netServerOnConnection"))?;
    let callback = super::net_internal_shared_vm::method(context, operation, "onconnection")?;
    let retained = context.retain(callback)?;
    shared.borrow_mut().net.server_on_connection = Some(retained);
    Ok(callback)
}

pub(crate) fn prune(runtime: &mut quench_runtime::Runtime<NodeHost>) {
    let shared = runtime.host_mut().shared_state();
    let entries = std::mem::take(&mut shared.borrow_mut().net.handle_identities);
    let mut live = Vec::with_capacity(entries.len());
    let mut dead = Vec::new();
    for (identity, id) in entries {
        if runtime.host_weak_root_is_live(identity) {
            live.push((identity, id));
        } else {
            runtime.release_host_weak_root(identity);
            dead.push(id);
        }
    }
    for id in dead {
        if !live.iter().any(|(_, existing)| *existing == id) {
            super::net_shared_vm::native_tcp_close(&mut shared.borrow_mut().tcp, id);
            super::native_async_wrap::collect_tcp(runtime, id);
        }
    }
    shared.borrow_mut().net.handle_identities = live;
}
