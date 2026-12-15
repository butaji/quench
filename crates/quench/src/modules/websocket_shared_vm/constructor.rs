//! `new WebSocket(url, protocols)`: the URL and subprotocol arguments, and the socket record the
//! constructor writes before the handshake starts.

use super::handshake::connect;
use super::*;
use crate::modules::webstreams_shared_vm::record;

fn is_token(text: &str) -> bool {
    !text.is_empty()
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte))
}

/// The requested subprotocols: a string or a sequence of strings, distinct tokens.
fn protocols(c: &mut Context<'_>, value: RootId) -> Result<Vec<String>, RootedError> {
    if is_undefined(c, value) {
        return Ok(Vec::new());
    }
    let list = if c.is_object_rooted(value)? {
        let iterator = c.iterator_rooted(value)?;
        let mut list = Vec::new();
        while let Some(item) = c.iterator_step_rooted(&iterator)? {
            list.push(c.to_string(item)?);
        }
        list
    } else {
        vec![c.to_string(value)?]
    };
    let distinct = list.iter().enumerate().all(|(index, protocol)| {
        !list[..index]
            .iter()
            .any(|seen| seen.eq_ignore_ascii_case(protocol))
    });
    if !distinct || !list.iter().all(|protocol| is_token(protocol)) {
        return Err(dom_exception(
            c,
            "Invalid Sec-WebSocket-Protocol value",
            "SyntaxError",
        ));
    }
    Ok(list)
}

/// The socket's URL: `http`/`https` read as `ws`/`wss`, no fragment.
fn socket_url(c: &mut Context<'_>, value: RootId) -> Result<url::Url, RootedError> {
    let text = String::from_utf16_lossy(&c.to_string_code_units(value)?);
    let mut url = match url::Url::parse(&text) {
        Ok(url) => url,
        Err(_) => return Err(dom_exception(c, "TypeError: Invalid URL", "SyntaxError")),
    };
    let scheme = match url.scheme() {
        "http" => Some("ws"),
        "https" => Some("wss"),
        _ => None,
    };
    if let Some(scheme) = scheme {
        let rewritten = format!("{scheme}{}", &url.as_str()[url.scheme().len()..]);
        url = url::Url::parse(&rewritten)
            .map_err(|_| RootedError::host("rewritten WebSocket URL no longer parses"))?;
    }
    if !matches!(url.scheme(), "ws" | "wss") {
        return Err(dom_exception(
            c,
            &format!("Expected a ws: or wss: protocol, got {}:", url.scheme()),
            "SyntaxError",
        ));
    }
    if url.fragment().is_some() || text.contains('#') {
        return Err(dom_exception(c, "Got fragment", "SyntaxError"));
    }
    Ok(url)
}

/// The socket record: its wrapper object, URL, initial binary type, empty protocol and
/// extensions, and the subprotocols requested.
fn new_socket_state(
    c: &mut Context<'_>,
    object: RootId,
    url: &url::Url,
    requested: &[String],
) -> Result<RootId, RootedError> {
    let url_value = c.string_rooted(url.as_str());
    let binary_type = c.string_rooted(BINARY_TYPES[0]);
    let empty = c.string_rooted("");
    let requested_values = requested
        .iter()
        .map(|protocol| c.string_rooted(protocol))
        .collect::<Vec<_>>();
    let requested_values = c.array_rooted(&requested_values)?;
    record(
        c,
        &[OBJECT, URL, BINARY_TYPE, PROTOCOL, EXTENSIONS, PROTOCOLS],
        &[
            object,
            url_value,
            binary_type,
            empty,
            empty,
            requested_values,
        ],
    )
}

/// `new WebSocket(url, protocols)`: validates the arguments, then starts the handshake.
pub(super) fn construct(c: &mut Context<'_>, args: &[RootId]) -> Outcome {
    crate::modules::util_shared_vm::require_new(c, INTERFACE, None)?;
    if args.is_empty() {
        let error =
            c.type_error_rooted("WebSocket constructor: 1 argument required, but 0 found.")?;
        return Err(c.throw(error));
    }
    let url = socket_url(c, args[0])?;
    let protocols_value = arg(c, args, 1);
    let requested = protocols(c, protocols_value)?;
    let family = crate::modules::events_shared_vm::event_family(c)?;
    let target = get(c, family, "eventTargetCtor")?;
    let new_target = c.new_target_rooted().unwrap_or(target);
    let object = c.construct_rooted(target, new_target, &[])?;
    let state = new_socket_state(c, object, &url, &requested)?;
    put_num(c, state, STATE, CONNECTING)?;
    web::put_flag(c, state, CLOSE_SENT, false)?;
    web::put_flag(c, state, CLOSE_RECEIVED, false)?;
    crate::modules::private_slots::write(c, object, SLOT, state)?;
    connect(c, state, &url, &requested)?;
    Ok(object)
}
