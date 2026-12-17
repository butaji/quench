//! `http2.connect(authority, options, listener)`: opens the socket for a client session, from the
//! authority's protocol, host and port, and wraps it in the session.

use super::*;
use crate::modules::util_shared_vm::{out_of_range, Decoration};

/// The protocol, port and host a `connect` target names.
struct Endpoint {
    protocol: String,
    port: String,
    host: String,
}

/// `http2.connect(authority, options, listener)`.
pub(in super::super) fn connect(
    c: &mut Context<'_>,
    authority: RootId,
    options: RootId,
    listener: RootId,
) -> Outcome {
    let (options, listener) = if c.is_callable_rooted(options)? {
        (c.undefined(), options)
    } else {
        (options, listener)
    };
    assert_is_object(c, options, "options", "Object")?;
    let options = spread(c, options)?;
    validate_max_origin_set_size(c, options)?;
    super::super::server::validate_session_options(c, options)?;
    let authority = if c.string_text(authority)?.is_some() {
        url(c, authority)?
    } else {
        authority
    };
    assert_is_object(c, authority, "authority", "string,Object,URL")?;
    let endpoint = endpoint_of(c, authority, options)?;
    let socket = open_socket(c, authority, options, &endpoint)?;
    let class = class(c, Class::ClientHttp2Session)?;
    let session = c.construct_rooted(class, class, &[options, socket])?;
    label_session(c, session, options, endpoint)?;
    if c.is_callable_rooted(listener)? {
        once(c, session, "connect", listener)?;
    }
    Ok(session)
}

/// Record the session's authority and protocol, its authority named by the server name, which
/// defaults to the host.
fn label_session(
    c: &mut Context<'_>,
    session: RootId,
    options: RootId,
    endpoint: Endpoint,
) -> Result<(), RootedError> {
    let Endpoint {
        protocol,
        port,
        host,
    } = endpoint;
    let servername = get(c, options, "servername")?;
    let name = if c.truthy_rooted(servername)? {
        c.to_string(servername)?
    } else {
        host
    };
    let authority_text = c.string_rooted(&format!("{name}:{port}"));
    put_slot(c, session, Slot::Authority, authority_text)?;
    let protocol = c.string_rooted(&protocol);
    put_slot(c, session, Slot::Protocol, protocol)
}

/// The origin set holds the session's own origin only, so its bound is just validated.
fn validate_max_origin_set_size(c: &mut Context<'_>, options: RootId) -> Result<(), RootedError> {
    let max_origin_set_size = get(c, options, "maxOriginSetSize")?;
    if !is_nullish(c, max_origin_set_size)
        && validate_number(c, max_origin_set_size, "options.maxOriginSetSize")? < 0.0
    {
        return Err(out_of_range(
            c,
            "options.maxOriginSetSize",
            ">= 0",
            max_origin_set_size,
            Decoration::Shown,
        ));
    }
    Ok(())
}

/// The protocol, port and host of a `connect` target: the authority's own values, then the
/// options', then the defaults.
fn endpoint_of(
    c: &mut Context<'_>,
    authority: RootId,
    options: RootId,
) -> Result<Endpoint, RootedError> {
    let own_protocol = get(c, authority, "protocol")?;
    let option_protocol = get(c, options, "protocol")?;
    let protocol = if c.truthy_rooted(own_protocol)? {
        c.to_string(own_protocol)?
    } else if c.truthy_rooted(option_protocol)? {
        c.to_string(option_protocol)?
    } else {
        HTTPS_PROTOCOL.to_owned()
    };
    let port = port_of(c, authority, own_protocol)?;
    let host = host_of(c, authority)?;
    Ok(Endpoint {
        protocol,
        port,
        host,
    })
}

/// The authority's port, else the default of its protocol.
fn port_of(
    c: &mut Context<'_>,
    authority: RootId,
    own_protocol: RootId,
) -> Result<String, RootedError> {
    let port_value = get(c, authority, "port")?;
    let port_text = if is_undefined(c, port_value) {
        String::new()
    } else {
        c.to_string(port_value)?
    };
    Ok(if !port_text.is_empty() {
        port_text
    } else if c.to_string(own_protocol)? == HTTP_PROTOCOL {
        HTTP_PORT.to_owned()
    } else {
        HTTPS_PORT.to_owned()
    })
}

/// The authority's hostname without IPv6 brackets, else its host, else `localhost`.
fn host_of(c: &mut Context<'_>, authority: RootId) -> Result<String, RootedError> {
    let hostname = get(c, authority, "hostname")?;
    let host_value = get(c, authority, "host")?;
    Ok(if c.truthy_rooted(hostname)? {
        let host = c.to_string(hostname)?;
        match host.strip_prefix('[') {
            Some(inner) => inner[..inner.len().saturating_sub(1)].to_owned(),
            None => host,
        }
    } else if c.truthy_rooted(host_value)? {
        c.to_string(host_value)?
    } else {
        "localhost".to_owned()
    })
}

/// The socket of a session: the `createConnection` option's, else one the protocol opens.
fn open_socket(
    c: &mut Context<'_>,
    authority: RootId,
    options: RootId,
    endpoint: &Endpoint,
) -> Outcome {
    let create_connection = get(c, options, "createConnection")?;
    if c.is_callable_rooted(create_connection)? {
        let undefined = c.undefined();
        return c.call_rooted(create_connection, undefined, &[authority, options]);
    }
    match endpoint.protocol.as_str() {
        HTTP_PROTOCOL => connect_plain(c, options, endpoint),
        HTTPS_PROTOCOL => connect_tls(c, options, endpoint),
        _ => Err(throw(c, Fault::UnsupportedProtocol, &[&endpoint.protocol])),
    }
}

/// `net.connect` to the endpoint, with the options assigned over its port and host.
fn connect_plain(c: &mut Context<'_>, options: RootId, endpoint: &Endpoint) -> Outcome {
    let net = crate::host::shared_vm::commonjs::net_module(c)?;
    let connect_options = c.object_rooted()?;
    let port_root = c.string_rooted(&endpoint.port);
    put(c, connect_options, "port", port_root)?;
    let host_root = c.string_rooted(&endpoint.host);
    put(c, connect_options, "host", host_root)?;
    assign(c, connect_options, options)?;
    call_method(c, net, "connect", &[connect_options])
}

/// `tls.connect` to the endpoint, its server name the host unless the host is an address.
fn connect_tls(c: &mut Context<'_>, options: RootId, endpoint: &Endpoint) -> Outcome {
    let tls = crate::host::shared_vm::commonjs::tls_module(c)?;
    let net = crate::host::shared_vm::commonjs::net_module(c)?;
    let host_root = c.string_rooted(&endpoint.host);
    let is_ip = call_method(c, net, "isIP", &[host_root])?;
    let servername = if c.truthy_rooted(is_ip)? {
        None
    } else {
        Some(endpoint.host.as_str())
    };
    let tls_options = super::super::server::tls_options(c, options, servername)?;
    let port_root = c.string_rooted(&endpoint.port);
    call_method(c, tls, "connect", &[port_root, host_root, tls_options])
}
