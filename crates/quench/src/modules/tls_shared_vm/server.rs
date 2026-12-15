//! TLS Server projects accepted TCP owners into actual SSL sessions.
use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use crate::modules::js::{FOURTH_ARGUMENT, THIRD_ARGUMENT, call_method, get, set};
use quench_runtime::{NativeContext, RootId, RootedError};

/// The handshake deadline a server gives each connection unless `handshakeTimeout` sets
/// one, in milliseconds (`120 * 1000`).
const DEFAULT_HANDSHAKE_TIMEOUT: f64 = 120_000.0;

/// The private slot holding a server's effective handshake timeout (`kHandshakeTimeout`).
fn handshake_timeout_slot(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    crate::host::shared_vm::commonjs::cached_native_binding(
        context,
        "\0tls:handshakeTimeout",
        |context| Ok(context.private_symbol_rooted(Some("kHandshakeTimeout"))),
    )
}

pub(crate) fn create(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let api = super::facade::install(context)?;
    let constructor = get(context, api, "serverConstructor")?;
    context.construct_rooted(constructor, constructor, args)
}
pub(crate) fn construct(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let receiver = args[0];
    let target = args[1];
    let undefined = context.undefined();
    let options = args.get(THIRD_ARGUMENT).copied().unwrap_or(undefined);
    let listener = args.get(FOURTH_ARGUMENT).copied().unwrap_or(undefined);
    if context
        .rooted_value(target)
        .is_some_and(|value| value.is_undefined())
    {
        return create(context, undefined, &[options, listener]);
    }
    let (options, listener) = normalize_options(context, options, listener, undefined)?;
    apply_handshake_timeout(context, receiver, options)?;
    let sni_callback = get(context, options, "SNICallback")?;
    if context.truthy_rooted(sni_callback)? && !context.is_callable_rooted(sni_callback)? {
        return Err(super::super::util_shared_vm::argument_type_error(
            context,
            sni_callback,
            "options.SNICallback",
            "function",
        )?);
    }
    apply_request_fields(context, receiver, options)?;
    let api = super::facade::install(context)?;
    apply_alpn_fields(context, api, receiver, options, undefined)?;
    call_method(context, receiver, "setSecureContext", &[options])?;
    initialize_base(context, api, receiver, options, listener)?;
    Ok(receiver)
}

/// Runs net.Server's constructor on the receiver, then attaches the optional secureConnection listener.
fn initialize_base(
    context: &mut NativeContext<'_>,
    api: RootId,
    receiver: RootId,
    options: RootId,
    listener: RootId,
) -> Result<(), RootedError> {
    let net = get(context, api, "identityNet")?;
    let base = get(context, net, "Server")?;
    let connection =
        context.host_function(crate::host::shared_vm::operation!("tlsServerConnection"))?;
    context.call_rooted(base, receiver, &[options, connection])?;
    if context.truthy_rooted(listener)? {
        let secure = context.string_rooted("secureConnection");
        call_method(context, receiver, "on", &[secure, listener])?;
    }
    Ok(())
}

/// A callable second argument is the listener; absent options become a null-prototype object.
fn normalize_options(
    context: &mut NativeContext<'_>,
    options: RootId,
    listener: RootId,
    undefined: RootId,
) -> Result<(RootId, RootId), RootedError> {
    let (mut options, mut listener) = (options, listener);
    if context.is_callable_rooted(options)? {
        listener = options;
        options = undefined;
    }
    if context
        .rooted_value(options)
        .is_some_and(|value| value.is_null() || value.is_undefined())
    {
        options = context.object_rooted()?;
        let null = context.null();
        context.set_prototype_rooted(options, null)?;
    } else if !context.is_object_rooted(options)? {
        return Err(super::super::util_shared_vm::argument_type_error(
            context, options, "options", "Object",
        )?);
    }
    Ok((options, listener))
}

/// Stores the effective handshake timeout in the server's private slot.
fn apply_handshake_timeout(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    options: RootId,
) -> Result<(), RootedError> {
    // Node's TLS Server validates the effective handshake timeout after
    // applying its default (so falsy values keep the default semantics).
    // This facade constructs Server directly rather than using Node's
    // internal/tls/wrap.js constructor, so perform that public validation here.
    let handshake_timeout = get(context, options, "handshakeTimeout")?;
    if context.truthy_rooted(handshake_timeout)?
        && context
            .rooted_value(handshake_timeout)
            .and_then(|value| value.as_number())
            .is_none()
    {
        return Err(super::super::util_shared_vm::argument_type_error(
            context,
            handshake_timeout,
            "options.handshakeTimeout",
            "number",
        )?);
    }
    let handshake_timeout = if context.truthy_rooted(handshake_timeout)? {
        handshake_timeout
    } else {
        context.number(DEFAULT_HANDSHAKE_TIMEOUT)
    };
    let slot = handshake_timeout_slot(context)?;
    install_members(
        context,
        receiver,
        &[Member::Data(Key::Rooted(slot), DataValue::Capture(0))],
        Attrs::HIDDEN,
        &[handshake_timeout],
    )?;
    Ok(())
}

/// The server's SNI registry, requestCert and rejectUnauthorized policy.
fn apply_request_fields(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    options: RootId,
) -> Result<(), RootedError> {
    let contexts = context.array_rooted(&[])?;
    set(context, receiver, "_contexts", contexts)?;
    let request = get(context, options, "requestCert")?;
    let request = context
        .rooted_value(request)
        .is_some_and(|value| value.as_bool() == Some(true));
    let request = context.boolean(request);
    set(context, receiver, "requestCert", request)?;
    let reject = get(context, options, "rejectUnauthorized")?;
    let reject = !context
        .rooted_value(reject)
        .is_some_and(|value| value.as_bool() == Some(false));
    let reject = context.boolean(reject);
    set(context, receiver, "rejectUnauthorized", reject)
}

/// The wire-format ALPN list and the ALPN callback the server exposes.
fn apply_alpn_fields(
    context: &mut NativeContext<'_>,
    api: RootId,
    receiver: RootId,
    options: RootId,
    undefined: RootId,
) -> Result<(), RootedError> {
    let tls_module = get(context, api, "module")?;
    let convert_alpn = get(context, tls_module, "convertALPNProtocols")?;
    let alpn_protocols = get(context, options, "ALPNProtocols")?;
    let converted = context.object_rooted()?;
    // Node keeps the public Server.ALPNProtocols value as the wire-format
    // Buffer produced while normalizing the constructor options. Preserve
    // that projection as well as the encoded value used by TLS sockets.
    context.call_rooted(convert_alpn, undefined, &[alpn_protocols, converted])?;
    let alpn_protocols = get(context, converted, "ALPNProtocols")?;
    set(context, receiver, "ALPNProtocols", alpn_protocols)?;
    let alpn_callback = get(context, options, "ALPNCallback")?;
    set(context, receiver, "ALPNCallback", alpn_callback)
}
pub(crate) fn set_context(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let options = args.first().copied().unwrap_or_else(|| context.undefined());
    let api = super::facade::install(context)?;
    let module = get(context, api, "module")?;
    let secure = call_method(context, module, "createSecureContext", &[options])?;
    set(context, receiver, "_sharedCreds", secure)?;
    Ok(context.undefined())
}
pub(crate) fn connection(
    context: &mut NativeContext<'_>,
    server: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let api = super::facade::install(context)?;
    let constructor = get(context, api, "socketConstructor")?;
    let options = connection_options(context, server)?;
    let socket = context.construct_rooted(constructor, constructor, &[args[0], options])?;
    super::sessions::set_purpose(context, socket, super::sessions::Purpose::Server)?;
    forward_socket_events(context, api, server, socket)?;
    let undefined = context.undefined();
    super::socket::start(context, undefined, &[socket])?;
    Ok(context.undefined())
}

/// The options of a server-side socket, copied from the server's TLS settings.
fn connection_options(
    context: &mut NativeContext<'_>,
    server: RootId,
) -> Result<RootId, RootedError> {
    let options = context.object_rooted()?;
    let secure = get(context, server, "_sharedCreds")?;
    set(context, options, "secureContext", secure)?;
    let yes = context.boolean(true);
    set(context, options, "isServer", yes)?;
    set(context, options, "server", server)?;
    for name in [
        "requestCert",
        "rejectUnauthorized",
        "ALPNProtocols",
        "ALPNCallback",
    ] {
        let value = get(context, server, name)?;
        set(context, options, name, value)?;
    }
    let slot = handshake_timeout_slot(context)?;
    let handshake_timeout = context.get_property_rooted(server, slot)?;
    set(context, options, "handshakeTimeout", handshake_timeout)?;
    Ok(options)
}

/// Forwards a server socket's TLS errors and, when the server listens for them, its keylog events.
fn forward_socket_events(
    context: &mut NativeContext<'_>,
    api: RootId,
    server: RootId,
    socket: RootId,
) -> Result<(), RootedError> {
    // `onSocketTLSError` hears the TLS errors of a socket that has not released control;
    // once released, its unestablished socket's errors still reach the server.
    for (event, controlled) in [("_tlsError", true), ("error", false)] {
        let event = context.string_rooted(event);
        let controlled = context.boolean(controlled);
        let callback = context.host_function_with_data(
            crate::host::shared_vm::operation!("tlsServerSocketError"),
            controlled,
        )?;
        call_method(context, socket, "on", &[event, callback])?;
    }
    let event = context.string_rooted("keylog");
    let listeners = call_method(context, server, "listenerCount", &[event])?;
    if context.truthy_rooted(listeners)? {
        let forward = get(context, api, super::surface::SERVER_SOCKET_KEYLOG)?;
        call_method(context, socket, "on", &[event, forward])?;
    }
    Ok(())
}
pub(crate) fn socket_error(
    context: &mut NativeContext<'_>,
    socket: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let controlled = context.host_function_data()?;
    let controlled = context.truthy_rooted(controlled)?;
    let released = get(context, socket, "_controlReleased")?;
    let established = get(context, socket, "_secureEstablished")?;
    if controlled != context.truthy_rooted(released)? && !context.truthy_rooted(established)? {
        let options = get(context, socket, "_tlsOptions")?;
        let server = get(context, options, "server")?;
        let event = context.string_rooted("tlsClientError");
        let error = args.first().copied().unwrap_or_else(|| context.undefined());
        call_method(context, server, "emit", &[event, error, socket])?;
    }
    Ok(context.undefined())
}
