//! Completing the TLS handshake: authorization, identity checks and the secure events.
use super::info::define_issuer;
use super::*;

/// The handshake facts that completion reads from the live SSL object.
struct Handshake {
    result: i32,
    reason: String,
    peer: Option<openssl::x509::X509>,
    reused: bool,
    servername: Option<String>,
    alpn: Option<String>,
}

pub(crate) fn secure(
    context: &mut NativeContext<'_>,
    socket: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let options = get(context, socket, "_tlsOptions")?;
    clear_handshake_timeout(context, socket, options)?;
    let id = owner(context, socket)?;
    let session = super::super::sessions::owner(context, socket)?;
    let purpose = node_state(context)
        .borrow()
        .modules
        .tls_contexts
        .sessions
        .entries[session]
        .purpose;
    let handshake = snapshot(context, id)?;
    if matches!(purpose, super::super::sessions::Purpose::Direct) {
        return secure_direct(context, socket, id);
    }
    if matches!(purpose, super::super::sessions::Purpose::Server) {
        return secure_server(context, socket, options, id, handshake);
    }
    secure_client(context, socket, options, id, handshake)
}

fn clear_handshake_timeout(
    context: &mut NativeContext<'_>,
    socket: RootId,
    options: RootId,
) -> Result<(), RootedError> {
    if handshake_timeout(context, options)?.is_some() {
        let zero = context.number(0.0);
        let handler = get(context, socket, "_handleTimeout")?;
        call_method(context, socket, "setTimeout", &[zero, handler])?;
    }
    Ok(())
}

fn snapshot(context: &mut NativeContext<'_>, id: u64) -> Result<Handshake, RootedError> {
    let shared = node_state(context);
    let state = shared.borrow();
    let ssl = crate::modules::net_shared_vm::tls_info(&state.tcp, id)
        .ok_or_else(|| RootedError::host("TLS session disappeared"))?;
    let servername = super::super::contexts::peer_servername_index()
        .ok()
        .and_then(|index| ssl.ex_data(*index).cloned())
        .or_else(|| {
            ssl.servername(openssl::ssl::NameType::HOST_NAME)
                .map(str::to_owned)
        });
    let alpn = ssl.selected_alpn_protocol().map(|bytes| {
        bytes
            .iter()
            .map(|byte| char::from(*byte))
            .collect::<String>()
    });
    Ok(Handshake {
        result: ssl.verify_result().as_raw(),
        reason: ssl.verify_result().error_string().to_owned(),
        peer: ssl.peer_certificate(),
        reused: ssl.session_reused(),
        servername,
        alpn,
    })
}

fn authorize_transport(context: &mut NativeContext<'_>, id: u64) {
    crate::modules::net_shared_vm::authorize(&mut node_state(context).borrow_mut().tcp, id);
}

fn secure_direct(
    context: &mut NativeContext<'_>,
    socket: RootId,
    id: u64,
) -> Result<RootId, RootedError> {
    let yes = context.boolean(true);
    set(context, socket, "_secureEstablished", yes)?;
    authorize_transport(context, id);
    Ok(context.undefined())
}

/// Server completion publishes ALPN and SNI, then authorizes a requested client certificate.
fn secure_server(
    context: &mut NativeContext<'_>,
    socket: RootId,
    options: RootId,
    id: u64,
    handshake: Handshake,
) -> Result<RootId, RootedError> {
    publish_server_fields(context, socket, &handshake)?;
    let request = get(context, options, "requestCert")?;
    if context.truthy_rooted(request)?
        && authorize_client_cert(context, socket, options, &handshake)?
    {
        return Ok(context.undefined());
    }
    let no = context.boolean(false);
    let yes = context.boolean(true);
    set(context, socket, "secureConnecting", no)?;
    set(context, socket, "_secureEstablished", yes)?;
    authorize_transport(context, id);
    let server = get(context, options, "server")?;
    let event = context.string_rooted("secureConnection");
    let released = call_method(context, socket, "_releaseControl", &[])?;
    if context.truthy_rooted(released)? {
        call_method(context, server, "emit", &[event, socket])?;
    }
    Ok(context.undefined())
}

/// Publishes the negotiated ALPN protocol and the SNI name, neither authorized yet.
fn publish_server_fields(
    context: &mut NativeContext<'_>,
    socket: RootId,
    handshake: &Handshake,
) -> Result<(), RootedError> {
    let protocol = handshake
        .alpn
        .as_ref()
        .map(|protocol| context.string_rooted(protocol))
        .unwrap_or_else(|| context.boolean(false));
    set(context, socket, "alpnProtocol", protocol)?;
    // Node represents an absent server-side SNI name as false; null
    // makes checks such as servername !== false behave differently and
    // can leak a literal "null" into response headers.
    let servername = handshake
        .servername
        .as_ref()
        .map(|text| context.string_rooted(text))
        .unwrap_or_else(|| context.boolean(false));
    set(context, socket, "servername", servername)?;
    let no = context.boolean(false);
    set(context, socket, "authorized", no)?;
    Ok(())
}

/// Authorizes a server's client certificate; returns true when the socket was destroyed.
fn authorize_client_cert(
    context: &mut NativeContext<'_>,
    socket: RootId,
    options: RootId,
    handshake: &Handshake,
) -> Result<bool, RootedError> {
    let failure = if handshake.peer.is_none() {
        Some((
            openssl_sys::X509_V_ERR_UNABLE_TO_GET_ISSUER_CERT,
            "unable to get issuer certificate".to_owned(),
        ))
    } else if handshake.result != openssl_sys::X509_V_OK {
        Some((handshake.result, handshake.reason.clone()))
    } else {
        None
    };
    let Some((code, reason)) = failure else {
        let yes = context.boolean(true);
        set(context, socket, "authorized", yes)?;
        return Ok(false);
    };
    let error = verify_error(context, code, &reason)?;
    let code = get(context, error, "code")?;
    set(context, socket, "authorizationError", code)?;
    let reject = get(context, options, "rejectUnauthorized")?;
    if context.truthy_rooted(reject)? {
        call_method(context, socket, "destroy", &[])?;
        return Ok(true);
    }
    Ok(false)
}

/// Client completion checks the verification result and identity, then emits secureConnect.
fn secure_client(
    context: &mut NativeContext<'_>,
    socket: RootId,
    options: RootId,
    id: u64,
    handshake: Handshake,
) -> Result<RootId, RootedError> {
    let error = if handshake.result != openssl_sys::X509_V_OK {
        Some(verify_error(context, handshake.result, &handshake.reason)?)
    } else if !handshake.reused {
        check_peer_identity(context, options, handshake.peer)?
    } else {
        None
    };
    let authorized = context.boolean(error.is_none());
    set(context, socket, "authorized", authorized)?;
    if let Some(error) = error {
        if report_client_error(context, socket, options, error)? {
            return Ok(context.undefined());
        }
    }
    publish_client_fields(context, socket, handshake.servername, handshake.alpn)?;
    authorize_transport(context, id);
    // The sessions the peer issues reach the client as `session` events once this
    // notification has verified it (the transport's new-session announcements).
    let event = context.string_rooted("secureConnect");
    call_method(context, socket, "emit", &[event])?;
    Ok(context.undefined())
}

/// Records the client authorization error; returns true when rejectUnauthorized destroys the socket.
fn report_client_error(
    context: &mut NativeContext<'_>,
    socket: RootId,
    options: RootId,
    error: RootId,
) -> Result<bool, RootedError> {
    let code = get(context, error, "code")?;
    let code = if context.truthy_rooted(code)? {
        code
    } else {
        get(context, error, "message")?
    };
    set(context, socket, "authorizationError", code)?;
    let reject = get(context, options, "rejectUnauthorized")?;
    if !context
        .rooted_value(reject)
        .is_some_and(|value| value.as_bool() == Some(false))
    {
        call_method(context, socket, "destroy", &[error])?;
        return Ok(true);
    }
    Ok(false)
}

/// Marks the client connected and publishes its SNI name and negotiated ALPN protocol.
fn publish_client_fields(
    context: &mut NativeContext<'_>,
    socket: RootId,
    servername: Option<String>,
    alpn: Option<String>,
) -> Result<(), RootedError> {
    let false_value = context.boolean(false);
    let true_value = context.boolean(true);
    set(context, socket, "secureConnecting", false_value)?;
    set(context, socket, "_secureEstablished", true_value)?;
    let servername = servername
        .map(|text| context.string_rooted(&text))
        .unwrap_or_else(|| context.null());
    set(context, socket, "servername", servername)?;
    let alpn = alpn
        .map(|text| context.string_rooted(&text))
        .unwrap_or_else(|| context.boolean(false));
    set(context, socket, "alpnProtocol", alpn)
}

/// Runs the `checkServerIdentity` callback on the peer's leaf; its error, if any, is returned.
fn check_peer_identity(
    context: &mut NativeContext<'_>,
    options: RootId,
    peer: Option<openssl::x509::X509>,
) -> Result<Option<RootId>, RootedError> {
    let peer = peer.ok_or_else(|| RootedError::host("TLS peer certificate missing"))?;
    let cert = super::super::certificate::legacy(context, &peer)?;
    if super::super::certificate::multiline_name(peer.subject_name()).ok()
        == super::super::certificate::multiline_name(peer.issuer_name()).ok()
    {
        define_issuer(context, cert, cert)?;
    }
    let check = get(context, options, "checkServerIdentity")?;
    let servername = get(context, options, "servername")?;
    let hostname = if context.truthy_rooted(servername)? {
        servername
    } else {
        get(context, options, "host")?
    };
    let hostname = if context.truthy_rooted(hostname)? {
        hostname
    } else {
        context.string_rooted("localhost")
    };
    let result = context.call_rooted(check, options, &[hostname, cert])?;
    Ok(if context.truthy_rooted(result)? {
        Some(result)
    } else {
        None
    })
}
