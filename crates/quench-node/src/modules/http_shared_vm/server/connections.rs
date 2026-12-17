//! A server's tracked connections (lib/_http_server.js): the connection-checking interval that
//! times out stalled requests, closing idle connections, and the `close` of a server.

use super::socket::socket_error;
use super::*;
use crate::modules::node_errors_shared_vm::{build_coded, ErrorClass};

/// `httpServerPreClose(server)`.
pub(crate) fn pre_close(c: &mut Context<'_>, server: RootId) -> Result<(), RootedError> {
    call_method(c, server, "closeIdleConnections", &[])?;
    clear_checking_interval(c, server)
}

/// `Server.prototype.close(callback)`: the idle connections close, then the net server does.
pub(super) fn close_server(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    pre_close(c, this)?;
    let net = class(c, Class::Net)?;
    let net_server = get(c, net, "Server")?;
    let prototype = get(c, net_server, "prototype")?;
    let close = get(c, prototype, "close")?;
    c.call_rooted(close, this, args)?;
    Ok(this)
}

fn clear_checking_interval(c: &mut Context<'_>, server: RootId) -> Result<(), RootedError> {
    let interval = get_slot(c, server, Slot::ConnectionsCheckingInterval)?;
    if c.truthy_rooted(interval)? {
        let global = c.global_root()?;
        call_method(c, global, "clearInterval", &[interval])?;
    }
    Ok(())
}

/// The server's tracked connections, a `Set` made on first use.
pub(super) fn connections_set(c: &mut Context<'_>, server: RootId) -> Outcome {
    let tracked = get_slot(c, server, Slot::Connections)?;
    if !is_nullish(c, tracked) {
        return Ok(tracked);
    }
    let global = c.global_root()?;
    let set = get(c, global, "Set")?;
    let tracked = c.construct_rooted(set, set, &[])?;
    put_slot(c, server, Slot::Connections, tracked)?;
    Ok(tracked)
}

fn connections(c: &mut Context<'_>, server: RootId) -> Result<Vec<RootId>, RootedError> {
    let tracked = get_slot(c, server, Slot::Connections)?;
    if is_nullish(c, tracked) {
        return Ok(Vec::new());
    }
    let global = c.global_root()?;
    let array = get(c, global, "Array")?;
    let sockets = call_method(c, array, "from", &[tracked])?;
    c.array_like_values_rooted(sockets)
}

/// `closeAllConnections()`: every tracked socket is destroyed.
pub(super) fn close_all_connections(
    c: &mut Context<'_>,
    server: RootId,
) -> Result<(), RootedError> {
    for socket in connections(c, server)? {
        call_method(c, socket, "destroy", &[])?;
    }
    Ok(())
}

/// `closeIdleConnections()`: the sockets with no message in flight are destroyed.
pub(super) fn close_idle_connections(
    c: &mut Context<'_>,
    server: RootId,
) -> Result<(), RootedError> {
    for socket in connections(c, server)? {
        let parser = get(c, socket, "parser")?;
        if parsing::in_message(c, parser)? {
            continue;
        }
        let response = get(c, socket, "_httpMessage")?;
        if c.truthy_rooted(response)? && !truthy_member(c, response, "finished")? {
            continue;
        }
        call_method(c, socket, "destroy", &[])?;
    }
    Ok(())
}

/// `setupConnectionsTracking`, on `listening`: the connections set and the checking interval.
pub(super) fn track_connections(c: &mut Context<'_>, server: RootId) -> Result<(), RootedError> {
    connections_set(c, server)?;
    clear_checking_interval(c, server)?;
    let check = function(c, Member::CheckConnections, "checkConnections", &[server])?;
    let interval = get(c, server, "connectionsCheckingInterval")?;
    let global = c.global_root()?;
    let timer = call_method(c, global, "setInterval", &[check, interval])?;
    call_method(c, timer, "unref", &[])?;
    put_slot(c, server, Slot::ConnectionsCheckingInterval, timer)
}

/// `checkConnections`, captured by the tracking interval.
pub(super) fn check_captured(c: &mut Context<'_>) -> Result<(), RootedError> {
    let [server] = captured(c)?;
    check_connections(c, server)
}

/// A tracked socket whose message outlived its server's head or request timeout gets a request
/// timeout error.
fn check_connections(c: &mut Context<'_>, server: RootId) -> Result<(), RootedError> {
    let headers_timeout = number(c, server, "headersTimeout")?;
    let request_timeout = number(c, server, "requestTimeout")?;
    if headers_timeout == 0.0 && request_timeout == 0.0 {
        return Ok(());
    }
    for socket in connections(c, server)? {
        let parser = get(c, socket, "parser")?;
        if parsing::expired(c, parser, headers_timeout, request_timeout)? {
            let error = build_coded(
                c,
                ErrorClass::Error,
                crate::modules::codes::HTTP_REQUEST_TIMEOUT,
                "Request timeout",
            )?;
            let state = get_slot(c, socket, Slot::ConnectionState)?;
            socket_error(c, server, socket, state, error)?;
        }
    }
    Ok(())
}
