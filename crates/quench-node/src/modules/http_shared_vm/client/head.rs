//! A request's head: its flags before rendering, its keep-alive, and the fields it renders
//! (`headers` as given, else the defaults `Host`, `Authorization` and `Expect` produce).

use super::*;
use crate::host::shared_vm::operation;
use crate::modules::node_errors_shared_vm::{throw_coded, ErrorClass};

/// The methods whose requests carry no body by default.
const BODYLESS_METHODS: [&str; 6] = ["GET", "HEAD", "DELETE", "OPTIONS", "TRACE", "CONNECT"];

/// Where a request connects, and the `Host` field it names.
#[derive(Clone, Copy)]
pub(super) struct Endpoint {
    pub(super) host: RootId,
    pub(super) port: RootId,
    pub(super) default_port: RootId,
    pub(super) set_host: bool,
}

/// The request's flags before its head is rendered: chunking, lifecycle state, host and
/// protocol.
pub(super) fn request_flags(
    c: &mut Context<'_>,
    this: RootId,
    method_text: &str,
    protocol: RootId,
    host: RootId,
) -> Result<(), RootedError> {
    put_bool(
        c,
        this,
        "useChunkedEncodingByDefault",
        !BODYLESS_METHODS.contains(&method_text),
    )?;
    put_bool(c, this, "_ended", false)?;
    let null = c.null();
    put(c, this, "res", null)?;
    put_bool(c, this, "aborted", false)?;
    put(c, this, "timeoutCb", null)?;
    put_bool(c, this, "upgradeOrConnect", false)?;
    put(c, this, "parser", null)?;
    put(c, this, "maxHeadersCount", null)?;
    put_bool(c, this, "reusedSocket", false)?;
    put(c, this, "host", host)?;
    put(c, this, "protocol", protocol)
}

/// Whether an agent's sockets are reused, which decides the request's keep-alive.
pub(super) fn keep_alive_flags(
    c: &mut Context<'_>,
    this: RootId,
    agent: RootId,
) -> Result<(), RootedError> {
    let keep_alive = truthy_member(c, agent, "keepAlive")?;
    let max_sockets = number(c, agent, "maxSockets")?;
    let reusable = keep_alive || max_sockets.is_finite();
    put_bool(c, this, "_last", !reusable)?;
    put_bool(c, this, "shouldKeepAlive", reusable)
}

/// The request's head fields: its `headers` as given (or as raw lines), else the defaults.
pub(super) fn render_headers(
    c: &mut Context<'_>,
    this: RootId,
    options: RootId,
    method_text: &str,
    path: RootId,
    endpoint: Endpoint,
) -> Result<(), RootedError> {
    let headers = get(c, options, "headers")?;
    if c.is_array_rooted(headers)? {
        let first_line = format!("{method_text} {} HTTP/1.1\r\n", c.to_string(path)?);
        return outgoing::store_header(c, this, first_line, headers);
    }
    if c.truthy_rooted(headers)? {
        for key in c.enumerable_own_keys_rooted(headers, false, true)? {
            let value = c.get_property_rooted(headers, key)?;
            outgoing::set_header(c, this, key, value)?;
        }
    }
    set_default_host_header(c, this, endpoint)?;
    set_default_authorization(c, this, options)?;
    let expect = header(c, this, "expect")?;
    if c.truthy_rooted(expect)? {
        if truthy_member(c, this, "_header")? {
            return Err(throw_coded(
                c,
                ErrorClass::Error,
                crate::modules::codes::HTTP_HEADERS_SENT,
                "Cannot render headers after they are sent to the client",
            ));
        }
        implicit_header(c, this)?;
    }
    Ok(())
}

/// The `Host` value: the host, bracketed when it is an IPv6 literal, and the port unless it is
/// the default one.
fn host_field(c: &mut Context<'_>, endpoint: Endpoint) -> Result<String, RootedError> {
    let mut host_header = c.to_string(endpoint.host)?;
    if let Some(colon) = host_header.find(':') {
        if host_header[colon + 1..].contains(':') && !host_header.starts_with('[') {
            host_header = format!("[{host_header}]");
        }
    }
    let port_number = c.to_number(endpoint.port)?;
    let default_number = if c.truthy_rooted(endpoint.default_port)? {
        c.to_number(endpoint.default_port)?
    } else {
        f64::NAN
    };
    if c.truthy_rooted(endpoint.port)? && port_number != default_number {
        host_header.push(':');
        host_header.push_str(&c.to_string(endpoint.port)?);
    }
    Ok(host_header)
}

/// The `Host` field, when the request has a host, no field is set, and `setHost` allows it.
fn set_default_host_header(
    c: &mut Context<'_>,
    this: RootId,
    endpoint: Endpoint,
) -> Result<(), RootedError> {
    let existing_host = header(c, this, "host")?;
    if c.truthy_rooted(endpoint.host)? && !c.truthy_rooted(existing_host)? && endpoint.set_host {
        let host_header = host_field(c, endpoint)?;
        let name = c.string_rooted("Host");
        let value = c.string_rooted(&host_header);
        outgoing::set_header(c, this, name, value)?;
    }
    Ok(())
}

/// The `Authorization` field, when the options give `auth` and no field is set.
fn set_default_authorization(
    c: &mut Context<'_>,
    this: RootId,
    options: RootId,
) -> Result<(), RootedError> {
    let auth = get(c, options, "auth")?;
    let authorization = header(c, this, "authorization")?;
    if c.truthy_rooted(auth)? && !c.truthy_rooted(authorization)? {
        let global = c.global_root()?;
        // A lazy global read by name: its getter is linked with this read.
        let _ = operation!("bufferGlobalGet");
        let buffer = get(c, global, "Buffer")?;
        let bytes = call_method(c, buffer, "from", &[auth])?;
        let base64 = c.string_rooted("base64");
        let encoded = call_method(c, bytes, "toString", &[base64])?;
        let encoded = c.to_string(encoded)?;
        let name = c.string_rooted("Authorization");
        let value = c.string_rooted(&format!("Basic {encoded}"));
        outgoing::set_header(c, this, name, value)?;
    }
    Ok(())
}
