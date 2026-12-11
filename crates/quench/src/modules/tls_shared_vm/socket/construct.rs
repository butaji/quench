//! The TLS socket constructor: the net.Socket base, the TLS session, and wrapped transports.
use super::*;
use crate::modules::js::{FOURTH_ARGUMENT, THIRD_ARGUMENT};

pub(crate) fn construct(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let receiver = args[0];
    let wrapped = args[THIRD_ARGUMENT];
    let options = args[FOURTH_ARGUMENT];
    let is_server = get(context, options, "isServer")?;
    if context.truthy_rooted(is_server)? {
        check_sni_callback(context, options)?;
    }
    let prototype = socket_prototype(context, receiver, args)?;
    let api = super::super::facade::install(context)?;
    let socket = create_tls_socket(context, api, prototype, wrapped, options)?;
    initialize_fields(context, socket, options)?;
    bind_session(context, api, socket, options, is_server)?;
    if context.truthy_rooted(wrapped)? {
        adopt_wrapped(context, socket, wrapped)?;
    }
    super::super::handle::install(context, socket)?;
    attach_listeners(context, api, socket, options)?;
    if context.truthy_rooted(wrapped)? {
        upgrade_connected(context, socket)?;
    }
    if context.truthy_rooted(is_server)? {
        let undefined = context.undefined();
        start(context, undefined, &[socket])?;
    }
    schedule_init_read(context, socket, wrapped)?;
    Ok(socket)
}

/// The net.Socket base, given the TLS options, with its prototype set from `new.target`.
fn create_tls_socket(
    context: &mut NativeContext<'_>,
    api: RootId,
    prototype: RootId,
    wrapped: RootId,
    options: RootId,
) -> Result<RootId, RootedError> {
    let net = get(context, api, "identityNet")?;
    let base = get(context, net, "Socket")?;
    let net_options = net_socket_options(context, options, wrapped)?;
    let socket = context.construct_rooted(base, base, &[net_options])?;
    context.set_prototype_rooted(socket, prototype)?;
    Ok(socket)
}

/// Binds the secure context and creates the native session for the socket.
fn bind_session(
    context: &mut NativeContext<'_>,
    api: RootId,
    socket: RootId,
    options: RootId,
    is_server: RootId,
) -> Result<(), RootedError> {
    let secure_context = get(context, options, "secureContext")?;
    let secure_context = if context.truthy_rooted(secure_context)? {
        secure_context
    } else {
        let module = get(context, api, "module")?;
        call_method(context, module, "createSecureContext", &[options])?
    };
    set(context, options, "secureContext", secure_context)?;
    let inner = get(context, secure_context, "context")?;
    create_session(context, socket, inner, is_server, options)?;
    // A directly constructed server-side TLSSocket is already in its final
    // role.  Only tls.Server's connection factory assigns Purpose::Server
    // after construction, so preserve the public `isServer` option here too;
    // secure() uses the purpose to publish ALPN and server-side authorization
    // state once the handshake completes.
    if context.truthy_rooted(is_server)? {
        super::super::sessions::set_purpose(
            context,
            socket,
            super::super::sessions::Purpose::Server,
        )?;
    }
    Ok(())
}

fn check_sni_callback(context: &mut NativeContext<'_>, options: RootId) -> Result<(), RootedError> {
    let sni_callback = get(context, options, "SNICallback")?;
    if context.truthy_rooted(sni_callback)? && !context.is_callable_rooted(sni_callback)? {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            context,
            sni_callback,
            "options.SNICallback",
            "function",
        )?);
    }
    Ok(())
}

/// Use the actual `new.target` prototype for TLS wrappers. In particular,
/// server-side accepted sockets are created by the TLS Server path rather
/// than by tls.connect(), and still need the same TLSSocket identity while
/// retaining TLSSocket.prototype's net.Socket prototype chain.
fn socket_prototype(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let new_target = args.get(1).copied().unwrap_or_else(|| context.undefined());
    if context
        .rooted_value(new_target)
        .is_some_and(|value| value.is_undefined())
    {
        context.prototype_rooted(receiver)
    } else {
        get(context, new_target, "prototype")
    }
}

/// The options handed to the net.Socket base; a wrapped stream supplies its half-open policy.
fn net_socket_options(
    context: &mut NativeContext<'_>,
    options: RootId,
    wrapped: RootId,
) -> Result<RootId, RootedError> {
    let net_options = context.object_rooted()?;
    for name in [
        "allowHalfOpen",
        "highWaterMark",
        "onread",
        "signal",
        "noDelay",
        "keepAlive",
        "keepAliveInitialDelay",
    ] {
        let value = net_option_value(context, options, wrapped, name)?;
        set(context, net_options, name, value)?;
    }
    Ok(net_options)
}

/// One option as the net.Socket base receives it, with Node's projected defaults.
fn net_option_value(
    context: &mut NativeContext<'_>,
    options: RootId,
    wrapped: RootId,
    name: &str,
) -> Result<RootId, RootedError> {
    let mut value = get(context, options, name)?;
    if name == "allowHalfOpen"
        && !context
            .rooted_value(wrapped)
            .is_some_and(|value| value.is_undefined() || value.is_null())
    {
        // When a stream is supplied, Node inherits its half-open policy
        // from that stream and ignores the constructor option.
        value = get(context, wrapped, "allowHalfOpen")?;
    }
    // Node's net.Socket constructor initializes its internal option
    // symbols even when the TLS caller omits these settings. Project the
    // defaults through the same setter path so tls.connect() exposes
    // false/0 consistently on the wrapped socket.
    if context
        .rooted_value(value)
        .is_some_and(|value| value.is_undefined())
    {
        value = match name {
            "noDelay" | "keepAlive" => context.boolean(false),
            "keepAliveInitialDelay" => context.number(0.0),
            _ => value,
        };
    }
    Ok(value)
}

fn initialize_fields(
    context: &mut NativeContext<'_>,
    socket: RootId,
    options: RootId,
) -> Result<(), RootedError> {
    let true_value = context.boolean(true);
    let false_value = context.boolean(false);
    let null = context.null();
    for (name, value) in [
        ("encrypted", true_value),
        ("secureConnecting", true_value),
        ("authorized", false_value),
        ("authorizationError", null),
        ("servername", null),
        ("alpnProtocol", null),
        ("_secureEstablished", false_value),
    ] {
        set(context, socket, name, value)?;
    }
    set(context, socket, "_tlsOptions", options)?;
    set(context, socket, "_controlReleased", false_value)?;
    let error = context.string_rooted("error");
    let listener = get(context, socket, "_tlsError")?;
    call_method(context, socket, "on", &[error, listener])?;
    Ok(())
}

/// Takes over a wrapped stream: a physical socket transfers its identity and read handle.
fn adopt_wrapped(
    context: &mut NativeContext<'_>,
    socket: RootId,
    wrapped: RootId,
) -> Result<(), RootedError> {
    set(context, socket, "_parent", wrapped)?;
    // Node permits TLSSocket to wrap streams before they acquire a native
    // transport (including a fresh net.Socket and generic Duplex). Keep
    // the parent relationship in that case; once a native socket exists,
    // transfer its identity and read handle to the TLS wrapper as usual.
    if let Some(id) = physical_owner(context, wrapped)? {
        adopt_native_transport(context, socket, wrapped, id)?;
    }
    Ok(())
}

fn adopt_native_transport(
    context: &mut NativeContext<'_>,
    socket: RootId,
    wrapped: RootId,
    id: u64,
) -> Result<(), RootedError> {
    let shared = node_state(context);
    let retained = context.retain(socket)?;
    let old = {
        let mut state = shared.borrow_mut();
        let entry = state.net.sockets.get_mut(&id);
        let entry = entry.ok_or_else(|| RootedError::host("wrapped socket disappeared"))?;
        std::mem::replace(&mut entry.root, retained)
    };
    context.release_root(old);
    let id_root = context.number(id as f64);
    set(context, socket, "__quenchNetSocketId", id_root)?;
    let parent_handle = get(context, wrapped, "_handle")?;
    let reading = get(context, parent_handle, "reading")?;
    crate::modules::net_reference_shared_vm::install_socket_handle(context, id, socket)?;
    let handle = get(context, socket, "_handle")?;
    set(context, handle, "reading", reading)?;
    crate::modules::net_socket_read::redirect_parent_reading(context, parent_handle, handle)?;
    // Wrapping an in-flight net.Socket must retain its connect state.
    // TLS initialization schedules a read immediately; clearing these
    // flags makes it call readStart before the transport owns a connected
    // stream, which surfaces EINVAL instead of waiting for `connect`.
    let connecting = get(context, wrapped, "connecting")?;
    let pending = get(context, wrapped, "pending")?;
    set(context, socket, "connecting", connecting)?;
    set(context, socket, "pending", pending)?;
    Ok(())
}

fn attach_listeners(
    context: &mut NativeContext<'_>,
    api: RootId,
    socket: RootId,
    options: RootId,
) -> Result<(), RootedError> {
    let event = context.string_rooted("newListener");
    let listener = get(
        context,
        api,
        crate::modules::tls_shared_vm::surface::KEYLOG_NEW_LISTENER,
    )?;
    call_method(context, socket, "on", &[event, listener])?;
    if let Some(timeout) = handshake_timeout(context, options)? {
        let handler = get(context, socket, "_handleTimeout")?;
        call_method(context, socket, "setTimeout", &[timeout, handler])?;
    }
    let secure = context.string_rooted("secure");
    let callback = context.host_function(crate::host::shared_vm::operation!("tlsSocketSecure"))?;
    call_method(context, socket, "on", &[secure, callback])?;
    let connect = context.string_rooted("connect");
    let callback = context.host_function(crate::host::shared_vm::operation!("tlsSocketUpgrade"))?;
    call_method(context, socket, "once", &[connect, callback])?;
    Ok(())
}

/// Node allows construction around an unconnected net.Socket or a generic Duplex. Such objects
/// have no physical TCP owner yet, so there is no native session to upgrade at construction time.
fn upgrade_connected(context: &mut NativeContext<'_>, socket: RootId) -> Result<(), RootedError> {
    if let Some(id) = physical_owner(context, socket)? {
        let connected =
            crate::modules::net_shared_vm::is_connected(&node_state(context).borrow().tcp, id);
        if connected {
            let undefined = context.undefined();
            upgrade(context, undefined, &[socket])?;
        }
    }
    Ok(())
}

fn schedule_init_read(
    context: &mut NativeContext<'_>,
    socket: RootId,
    wrapped: RootId,
) -> Result<(), RootedError> {
    let global = context.global_root()?;
    let process = get(context, global, "process")?;
    let init = context.host_function(crate::host::shared_vm::operation!("tlsSocketInitRead"))?;
    call_method(context, process, "nextTick", &[init, socket, wrapped])?;
    Ok(())
}
