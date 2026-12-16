//! The connection a request opens: its connect options (a copy of the request's, with the port
//! and host it dials), the agent's hand-off, and the socket `createConnection` or `net` makes.

use super::options::validate_host;
use super::*;

/// A copy of the request's options, with the port it connects to (`connectOptions`).
pub(super) fn connection_options(
    c: &mut Context<'_>,
    options: RootId,
    default_port: RootId,
) -> Result<(RootId, RootId), RootedError> {
    let connect_options = c.null_object_rooted()?;
    for key in c.enumerable_own_keys_rooted(options, true, true)? {
        let value = c.get_property_rooted(options, key)?;
        c.set_property_rooted(connect_options, key, value, connect_options)?;
    }
    let port = get(c, options, "port")?;
    let port = if c.truthy_rooted(port)? {
        port
    } else if c.truthy_rooted(default_port)? {
        default_port
    } else {
        c.number(DEFAULT_PORT)
    };
    put(c, connect_options, "port", port)?;
    Ok((connect_options, port))
}

/// The host a connection dials (`hostname`, else `host`, else localhost), and whether the
/// request sets its `Host` field (`setHost`).
pub(super) fn connection_host(
    c: &mut Context<'_>,
    options: RootId,
    connect_options: RootId,
) -> Result<(RootId, bool), RootedError> {
    let hostname = get(c, options, "hostname")?;
    let hostname = validate_host(c, hostname, "hostname")?;
    let host_option = get(c, options, "host")?;
    let host = if c.truthy_rooted(hostname)? {
        hostname
    } else {
        let host = validate_host(c, host_option, "host")?;
        if c.truthy_rooted(host)? {
            host
        } else {
            c.string_rooted("localhost")
        }
    };
    put(c, connect_options, "host", host)?;
    let set_host = get(c, options, "setHost")?;
    let set_host = is_undefined(c, set_host) || c.truthy_rooted(set_host)?;
    Ok((host, set_host))
}

/// The request's socket path, when it is a Unix socket, replaces the connection's `path`.
fn pin_socket_path(
    c: &mut Context<'_>,
    connect_options: RootId,
    socket_path: RootId,
) -> Result<(), RootedError> {
    let path = get(c, connect_options, "path")?;
    if c.truthy_rooted(path)? || c.truthy_rooted(socket_path)? {
        let key = c.string_rooted("path");
        if c.truthy_rooted(socket_path)? {
            c.set_property_rooted(connect_options, key, socket_path, connect_options)?;
        } else {
            c.delete_property_rooted(connect_options, key)?;
        }
    }
    Ok(())
}

/// Opens a connection of the request's own: through `createConnection`, else `net`.
pub(super) fn open_connection(
    c: &mut Context<'_>,
    this: RootId,
    connect_options: RootId,
    socket_path: RootId,
    create_connection: RootId,
) -> Result<(), RootedError> {
    put_bool(c, this, "_last", true)?;
    put_bool(c, this, "shouldKeepAlive", false)?;
    pin_socket_path(c, connect_options, socket_path)?;
    if c.is_callable_rooted(create_connection)? {
        create_socket_with(c, this, create_connection, connect_options)
    } else {
        let net = class(c, Class::Net)?;
        let socket = call_method(c, net, "createConnection", &[connect_options])?;
        call_method(c, this, "onSocket", &[socket]).map(drop)
    }
}

/// A `createConnection` callback that reports once: its socket, or its error, reaches the
/// request through `ConnectionCreated`.
fn create_socket_with(
    c: &mut Context<'_>,
    this: RootId,
    create_connection: RootId,
    connect_options: RootId,
) -> Result<(), RootedError> {
    let called = c.array_rooted(&[])?;
    let created = function(c, Member::ConnectionCreated, "", &[this, called])?;
    let undefined = c.undefined();
    match crate::modules::stream_shared_vm::attempt(c.call_rooted(
        create_connection,
        undefined,
        &[connect_options, created],
    ))? {
        Ok(socket) => {
            if c.truthy_rooted(socket)? {
                let null = c.null();
                c.call_rooted(created, undefined, &[null, socket])?;
            }
        }
        Err(error) => {
            c.call_rooted(created, undefined, &[error])?;
        }
    }
    Ok(())
}

/// `createConnection`'s callback, `ConnectionCreated`: called at most once. An error is emitted
/// on the next tick; a socket is handed to the request.
pub(super) fn connection_created_nt(
    c: &mut Context<'_>,
    args: &[RootId],
) -> Result<(), RootedError> {
    let [request, called] = captured(c)?;
    if truthy_member(c, called, "0")? {
        return Ok(());
    }
    put_bool(c, called, "0", true)?;
    let (error, socket) = (arg(c, args, 0), arg(c, args, 1));
    if c.truthy_rooted(error)? {
        let nop = crate::modules::stream_shared_vm::intrinsic(c, |i| i.nop)?;
        let emit_error = function(c, outgoing::Member::EmitError, "", &[request, error, nop])?;
        next_tick(c, emit_error, &[])?;
    } else {
        call_method(c, request, "onSocket", &[socket])?;
    }
    Ok(())
}
