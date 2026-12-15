//! Rendering the message head: `_storeHeader` walks the headers the caller passed and the
//! message's own, renders each line, and settles the connection and body framing they imply.

use super::headers::{header_entries, joined};
use super::write::send;
use super::*;
use crate::modules::http_protocol::utc_date;
use crate::modules::keys::CRLF;
use crate::modules::node_errors_shared_vm::{ErrorClass, throw_coded};

/// A flat header list holds `name, value` pairs.
const HEADER_PAIR_LEN: usize = 2;
/// A repeated header with this many values or more is joined (cookies) or written per value.
const JOINABLE_VALUES: usize = 2;

/// What `_storeHeader` learns from the headers it renders.
#[derive(Default)]
struct HeaderState {
    connection: bool,
    content_length: bool,
    transfer_encoding: bool,
    date: bool,
    expect: bool,
    trailer: bool,
    header: String,
}

/// `value` holds `token` as a whole word (`/(?:^|\W)token(?:$|\W)/i`).
pub(crate) fn has_token(value: &str, token: &str) -> bool {
    let value = value.to_ascii_lowercase();
    let is_word = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_';
    value.match_indices(token).any(|(start, _)| {
        let bytes = value.as_bytes();
        let before = start == 0 || !is_word(bytes[start - 1]);
        let end = start + token.len();
        let after = end == bytes.len() || !is_word(bytes[end]);
        before && after
    })
}

fn match_header(
    c: &mut Context<'_>,
    this: RootId,
    state: &mut HeaderState,
    field: &str,
    value: &str,
) -> Result<(), RootedError> {
    match field.to_ascii_lowercase().as_str() {
        "connection" => {
            state.connection = true;
            put_bool(c, this, "_removedConnection", false)?;
            if has_token(value, "close") {
                put_bool(c, this, "_last", true)?;
            } else {
                put_bool(c, this, "shouldKeepAlive", true)?;
            }
        }
        "transfer-encoding" => {
            state.transfer_encoding = true;
            put_bool(c, this, "_removedTE", false)?;
            if has_token(value, "chunked") {
                put_bool(c, this, "chunkedEncoding", true)?;
            }
        }
        "content-length" => {
            state.content_length = true;
            let length = value.trim().parse::<f64>().unwrap_or(f64::NAN);
            put_number(c, this, "_contentLength", length)?;
            put_bool(c, this, "_removedContLen", false)?;
        }
        "date" => state.date = true,
        "expect" => state.expect = true,
        "trailer" => state.trailer = true,
        "keep-alive" => put_bool(c, this, "_defaultKeepAlive", false)?,
        _ => {}
    }
    Ok(())
}

fn store_header_line(
    c: &mut Context<'_>,
    this: RootId,
    state: &mut HeaderState,
    key: RootId,
    value: RootId,
    validate: bool,
) -> Result<(), RootedError> {
    if validate {
        validate_header_value(c, key, value)?;
    }
    let key = c.to_string(key)?;
    let value = c.to_string(value)?;
    state.header.push_str(&format!("{key}: {value}{CRLF}"));
    match_header(c, this, state, &key, &value)
}

fn process_header(
    c: &mut Context<'_>,
    this: RootId,
    state: &mut HeaderState,
    key: RootId,
    value: RootId,
    validate: bool,
) -> Result<(), RootedError> {
    if validate {
        let undefined = c.undefined();
        validate_header_name(c, key, undefined)?;
    }
    if c.is_array_rooted(value)? {
        let values = c.array_like_values_rooted(value)?;
        let cookie = c
            .string_text(key)?
            .is_some_and(|key| key.eq_ignore_ascii_case("cookie"));
        if values.len() < JOINABLE_VALUES || !cookie {
            for value in values {
                store_header_line(c, this, state, key, value, validate)?;
            }
            return Ok(());
        }
        let value = joined(c, value, "; ")?;
        return store_header_line(c, this, state, key, value, validate);
    }
    store_header_line(c, this, state, key, value, validate)
}

/// `OutgoingMessage.prototype._storeHeader(firstLine, headers)`: render the head.
pub(crate) fn store_header(
    c: &mut Context<'_>,
    this: RootId,
    first_line: String,
    headers: RootId,
) -> Result<(), RootedError> {
    let mut state = HeaderState {
        header: first_line,
        ..HeaderState::default()
    };
    store_fields(c, this, &mut state, headers)?;
    date_header(c, this, &mut state)?;
    connection_header(c, this, &mut state)?;
    body_header(c, this, &mut state)?;
    finish_head(c, this, &mut state)
}

/// The caller's headers: the message's own store, an array of pairs or a flat list, or the
/// keys of a `Headers`-like object.
fn store_fields(
    c: &mut Context<'_>,
    this: RootId,
    state: &mut HeaderState,
    headers: RootId,
) -> Result<(), RootedError> {
    let own = get_slot(c, this, Slot::OutHeaders)?;
    if is_nullish(c, headers) {
        return Ok(());
    }
    if c.strict_equal_rooted(headers, own)? {
        for (_, name, value) in header_entries(c, this)? {
            process_header(c, this, state, name, value, false)?;
        }
        Ok(())
    } else if c.is_array_rooted(headers)? {
        store_header_array(c, this, state, headers)
    } else {
        for key in c.enumerable_own_keys_rooted(headers, false, true)? {
            let value = c.get_property_rooted(headers, key)?;
            process_header(c, this, state, key, value, true)?;
        }
        Ok(())
    }
}

/// An array of `[name, value]` pairs, or a flat `[name, value, name, value, ...]` list.
fn store_header_array(
    c: &mut Context<'_>,
    this: RootId,
    state: &mut HeaderState,
    headers: RootId,
) -> Result<(), RootedError> {
    let items = c.array_like_values_rooted(headers)?;
    let nested = match items.first() {
        Some(&first) => c.is_array_rooted(first)?,
        None => false,
    };
    if nested {
        for entry in items {
            let (key, value) = (get(c, entry, "0")?, get(c, entry, "1")?);
            process_header(c, this, state, key, value, true)?;
        }
        return Ok(());
    }
    if items.len() % HEADER_PAIR_LEN != 0 {
        return Err(
            match crate::modules::util_shared_vm::argument_value_error(
                c,
                headers,
                "headers",
                "is invalid",
            ) {
                Ok(error) | Err(error) => error,
            },
        );
    }
    for pair in items.chunks(HEADER_PAIR_LEN) {
        process_header(c, this, state, pair[0], pair[1], true)?;
    }
    Ok(())
}

/// The `Date` header, when the message sends one and the caller did not set it.
fn date_header(
    c: &mut Context<'_>,
    this: RootId,
    state: &mut HeaderState,
) -> Result<(), RootedError> {
    if truthy_member(c, this, "sendDate")? && !state.date {
        state
            .header
            .push_str(&format!("Date: {}{CRLF}", utc_date()));
    }
    Ok(())
}

/// Status-dependent persistence, then the `Connection` header unless the caller set one.
fn connection_header(
    c: &mut Context<'_>,
    this: RootId,
    state: &mut HeaderState,
) -> Result<(), RootedError> {
    let status = get(c, this, "statusCode")?;
    let status = c.rooted_value(status).and_then(|value| value.as_number());
    if truthy_member(c, this, "chunkedEncoding")? && matches!(status, Some(204.0 | 304.0)) {
        put_bool(c, this, "chunkedEncoding", false)?;
        put_bool(c, this, "shouldKeepAlive", false)?;
    }
    let keep_alive = truthy_member(c, this, "shouldKeepAlive")?;
    if truthy_member(c, this, "_removedConnection")? {
        put_bool(c, this, "_last", !keep_alive)?;
    } else if !state.connection {
        connection_line(c, this, state, keep_alive)?;
    }
    Ok(())
}

/// The `Connection` line the message renders: `close`, or `keep-alive` with its timeout.
fn connection_line(
    c: &mut Context<'_>,
    this: RootId,
    state: &mut HeaderState,
    keep_alive: bool,
) -> Result<(), RootedError> {
    let send_keep_alive = keep_alive
        && (state.content_length
            || truthy_member(c, this, "useChunkedEncodingByDefault")?
            || truthy_member(c, this, "agent")?);
    if send_keep_alive && truthy_member(c, this, "maxRequestsOnConnectionReached")? {
        state.header.push_str("Connection: close\r\n");
    } else if send_keep_alive {
        state.header.push_str("Connection: keep-alive\r\n");
        keep_alive_timeout(c, this, state)?;
    } else {
        put_bool(c, this, "_last", true)?;
        state.header.push_str("Connection: close\r\n");
    }
    Ok(())
}

/// The `Keep-Alive` header's timeout in seconds, and the request cap when one is set.
fn keep_alive_timeout(
    c: &mut Context<'_>,
    this: RootId,
    state: &mut HeaderState,
) -> Result<(), RootedError> {
    let timeout = number(c, this, "_keepAliveTimeout")?;
    if timeout > 0.0 && truthy_member(c, this, "_defaultKeepAlive")? {
        use crate::modules::net_socket_options::MILLISECONDS_PER_SECOND;
        let seconds = (timeout / MILLISECONDS_PER_SECOND).floor();
        let max_requests = get(c, this, "_maxRequestsPerSocket")?;
        let max_requests = c
            .rooted_value(max_requests)
            .and_then(|value| value.as_number())
            .unwrap_or(0.0)
            .trunc();
        let max = if max_requests > 0.0 {
            format!(", max={max_requests}")
        } else {
            String::new()
        };
        state
            .header
            .push_str(&format!("Keep-Alive: timeout={seconds}{max}{CRLF}"));
    }
    Ok(())
}

/// The body's delimiting header: `Content-Length` or chunked, unless the caller set one.
fn body_header(
    c: &mut Context<'_>,
    this: RootId,
    state: &mut HeaderState,
) -> Result<(), RootedError> {
    if state.content_length || state.transfer_encoding {
        return Ok(());
    }
    if !truthy_member(c, this, "_hasBody")? {
        put_bool(c, this, "chunkedEncoding", false)?;
    } else if !truthy_member(c, this, "useChunkedEncodingByDefault")? {
        put_bool(c, this, "_last", true)?;
    } else {
        let length = get(c, this, "_contentLength")?;
        let length = c.rooted_value(length).and_then(|value| value.as_number());
        if let (false, false, Some(length)) = (
            state.trailer,
            truthy_member(c, this, "_removedContLen")?,
            length,
        ) {
            state
                .header
                .push_str(&format!("Content-Length: {length}{CRLF}"));
        } else if !truthy_member(c, this, "_removedTE")? {
            state.header.push_str("Transfer-Encoding: chunked\r\n");
            put_bool(c, this, "chunkedEncoding", true)?;
        } else {
            put_bool(c, this, "_last", true)?;
        }
    }
    Ok(())
}

/// Trailers need chunked framing; the rendered head is then stored and any `Expect`
/// continuation is sent with it.
fn finish_head(
    c: &mut Context<'_>,
    this: RootId,
    state: &mut HeaderState,
) -> Result<(), RootedError> {
    if !truthy_member(c, this, "chunkedEncoding")? && state.trailer {
        return Err(throw_coded(
            c,
            ErrorClass::Error,
            crate::modules::codes::HTTP_TRAILER_INVALID,
            "Trailers are invalid with this transfer encoding",
        ));
    }
    state.header.push_str(CRLF);
    let header = c.string_rooted(&state.header);
    put(c, this, "_header", header)?;
    put_bool(c, this, "_headerSent", false)?;
    if state.expect {
        let empty = c.string_rooted("");
        let undefined = c.undefined();
        send(c, this, empty, undefined, undefined)?;
    }
    Ok(())
}
