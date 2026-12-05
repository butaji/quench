//! The opening handshake: the upgrade request the socket sends over `http`/`https`, and the
//! response that validates it (RFC 6455, section 4).

use super::*;
use crate::modules::host_members::function;

/// RFC 6455's handshake: the key GUID, the version and the key's byte length.
const ACCEPT_GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
const VERSION: &str = "13";
const KEY_BYTES: usize = 16;
const SWITCHING_PROTOCOLS: f64 = 101.0;

fn on(
    c: &mut Context<'_>,
    emitter: RootId,
    event: &str,
    member: Member,
    state: RootId,
) -> Result<(), RootedError> {
    let listener = function(c, member, "", &[state])?;
    let event = c.string_rooted(event);
    call_method(c, emitter, "on", &[event, listener]).map(drop)
}

fn accept_for(key: &str) -> String {
    let digest = crate::modules::crypto_sha1::digest(format!("{key}{ACCEPT_GUID}").as_bytes());
    crate::modules::buffer_codec::base64_encode(&digest, true, false)
}

/// A fresh base64 `Sec-WebSocket-Key`, kept on the socket for the accept check.
fn new_key(c: &mut Context<'_>, state: RootId) -> Result<String, RootedError> {
    let mut key = [0u8; KEY_BYTES];
    crate::modules::blob_shared_vm::fill_random(&mut key);
    let key = crate::modules::buffer_codec::base64_encode(&key, true, false);
    let key_value = c.string_rooted(&key);
    put(c, state, KEY, key_value)?;
    Ok(key)
}

/// The upgrade request's headers, as a JS object.
fn request_headers(
    c: &mut Context<'_>,
    key: String,
    protocols: &[String],
) -> Result<RootId, RootedError> {
    let headers = c.object_rooted()?;
    let mut entries = vec![
        ("upgrade", "websocket".to_owned()),
        ("connection", "upgrade".to_owned()),
        ("sec-websocket-key", key),
        ("sec-websocket-version", VERSION.to_owned()),
    ];
    if !protocols.is_empty() {
        entries.push(("sec-websocket-protocol", protocols.join(", ")));
    }
    for (name, value) in entries {
        let value = c.string_rooted(&value);
        put(c, headers, name, value)?;
    }
    Ok(headers)
}

/// Opens the handshake request.
pub(super) fn connect(
    c: &mut Context<'_>,
    state: RootId,
    url: &url::Url,
    protocols: &[String],
) -> Result<(), RootedError> {
    let secure = url.scheme() == "wss";
    let module = if secure {
        crate::host::shared_vm::commonjs::https_module(c)?
    } else {
        crate::host::shared_vm::commonjs::http_module(c)?
    };
    let key = new_key(c, state)?;
    let headers = request_headers(c, key, protocols)?;
    let target = format!(
        "{}{}",
        if secure { "https" } else { "http" },
        &url.as_str()[url.scheme().len()..]
    );
    let target = c.string_rooted(&target);
    let method = c.string_rooted("GET");
    let options = literal(c, &["method", "headers"], &[method, headers])?;
    let request = call_method(c, module, "request", &[target, options])?;
    put(c, state, REQUEST, request)?;
    on(c, request, "upgrade", Member::OnUpgrade, state)?;
    on(c, request, "response", Member::OnResponse, state)?;
    on(c, request, "error", Member::OnRequestError, state)?;
    call_method(c, request, "end", &[]).map(drop)
}

fn header(c: &mut Context<'_>, message: RootId, name: &str) -> Result<Option<String>, RootedError> {
    let headers = get(c, message, "headers")?;
    let value = get(c, headers, name)?;
    if is_undefined(c, value) {
        return Ok(None);
    }
    Ok(Some(c.to_string(value)?))
}

/// The upgrade response's status and its `Upgrade`, `Connection` and accept headers.
fn handshake_is_valid(
    c: &mut Context<'_>,
    message: RootId,
    status: f64,
    key: &str,
) -> Result<bool, RootedError> {
    let upgrade = header(c, message, "upgrade")?.unwrap_or_default();
    let connection = header(c, message, "connection")?.unwrap_or_default();
    let accept = header(c, message, "sec-websocket-accept")?.unwrap_or_default();
    Ok(status == SWITCHING_PROTOCOLS
        && upgrade.eq_ignore_ascii_case("websocket")
        && connection
            .split(',')
            .any(|token| token.trim().eq_ignore_ascii_case("upgrade"))
        && accept == accept_for(key))
}

/// Whether the server's subprotocol is empty or one the socket requested.
fn protocol_offered(
    c: &mut Context<'_>,
    state: RootId,
    protocol: &str,
) -> Result<bool, RootedError> {
    let requested = get(c, state, PROTOCOLS)?;
    let requested = c.array_like_values_rooted(requested)?;
    let mut offered = Vec::new();
    for value in requested {
        offered.push(c.to_string(value)?);
    }
    Ok(protocol.is_empty() || offered.iter().any(|offered| offered == protocol))
}

/// The upgrade: the socket is open once the response validates.
pub(super) fn on_upgrade(
    c: &mut Context<'_>,
    state: RootId,
    message: RootId,
    socket: RootId,
    head: RootId,
) -> Result<(), RootedError> {
    put(c, state, SOCKET, socket)?;
    let status = num(c, message, "statusCode")?;
    let key = get(c, state, KEY)?;
    let key = c.to_string(key)?;
    if !handshake_is_valid(c, message, status, &key)? {
        return fail(c, state, "Received network error or non-101 status code.");
    }
    let protocol = header(c, message, "sec-websocket-protocol")?.unwrap_or_default();
    if !protocol_offered(c, state, &protocol)? {
        return fail(c, state, "Protocol was not set in the opening handshake.");
    }
    let protocol = c.string_rooted(&protocol);
    put(c, state, PROTOCOL, protocol)?;
    let extensions = header(c, message, "sec-websocket-extensions")?.unwrap_or_default();
    let extensions = c.string_rooted(&extensions);
    put(c, state, EXTENSIONS, extensions)?;
    put_num(c, state, STATE, OPEN)?;
    on(c, socket, "data", Member::OnData, state)?;
    on(c, socket, "close", Member::OnSocketClose, state)?;
    on(c, socket, "error", Member::OnSocketError, state)?;
    let event = crate::modules::event_target_shared_vm::trusted_event(c, "open")?;
    dispatch(c, state, event)?;
    if c.view_bytes_rooted(head)
        .is_some_and(|bytes| !bytes.is_empty())
    {
        on_data(c, state, head)?;
    }
    Ok(())
}
