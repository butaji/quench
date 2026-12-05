//! A request's response (lib/_http_client.js `parserOnIncomingClient`, `responseOnEnd`,
//! `responseKeepAlive`): the head routed to the request, and the socket handed back to its agent.

use super::socket::detach_parser_listeners;
use super::*;
use crate::modules::http2_shared_vm::compat::STATUS_CONTINUE;
use crate::modules::http2_shared_vm::stream::STATUS_NOT_MODIFIED;

/// `parserOnIncomingClient(res, shouldKeepAlive)`.
pub(crate) fn on_incoming(
    c: &mut Context<'_>,
    socket: RootId,
    response: RootId,
    keep_alive: bool,
) -> Result<HeadOutcome, RootedError> {
    let request = get(c, socket, "_httpMessage")?;
    if truthy_member(c, request, "res")? {
        call_method(c, socket, "destroy", &[])?;
        return Ok(HeadOutcome::Body);
    }
    put(c, request, "res", response)?;
    if truthy_member(c, response, "upgrade")? {
        return Ok(HeadOutcome::Upgrade);
    }
    let method = get(c, request, "method")?;
    let method = c.string_text(method)?.unwrap_or_default();
    if method == "CONNECT" {
        put_bool(c, response, "upgrade", true)?;
        return Ok(HeadOutcome::Upgrade);
    }
    let status = number(c, response, "statusCode")?;
    if is_informational(status as u16) {
        return informational_head(c, request, response, status);
    }
    close_unless_kept_alive(c, request, keep_alive)?;
    put(c, request, "res", response)?;
    put(c, response, "req", request)?;
    listen_response(c, socket, request, response)?;
    deliver_response(c, request, response)?;
    if method == "HEAD" {
        return Ok(HeadOutcome::SkipBody);
    }
    if status == STATUS_NOT_MODIFIED {
        put_bool(c, response, "complete", true)?;
        return Ok(HeadOutcome::SkipBody);
    }
    Ok(HeadOutcome::Body)
}

/// An informational head: `continue` for `100`, then `information` with its fields, and no
/// response.
fn informational_head(
    c: &mut Context<'_>,
    request: RootId,
    response: RootId,
    status: f64,
) -> Result<HeadOutcome, RootedError> {
    let null = c.null();
    put(c, request, "res", null)?;
    if status == STATUS_CONTINUE {
        emit(c, request, "continue", &[])?;
    }
    let information = c.object_rooted()?;
    for name in [
        "statusCode",
        "statusMessage",
        "httpVersion",
        "httpVersionMajor",
        "httpVersionMinor",
        "headers",
        "rawHeaders",
    ] {
        let value = get(c, response, name)?;
        put(c, information, name, value)?;
    }
    emit(c, request, "information", &[information])?;
    Ok(HeadOutcome::SkipBody)
}

/// The request's `shouldKeepAlive` is cleared unless the response keeps the socket alive.
fn close_unless_kept_alive(
    c: &mut Context<'_>,
    request: RootId,
    keep_alive: bool,
) -> Result<(), RootedError> {
    if truthy_member(c, request, "shouldKeepAlive")?
        && !keep_alive
        && !truthy_member(c, request, "upgradeOrConnect")?
    {
        put_bool(c, request, "shouldKeepAlive", false)?;
    }
    Ok(())
}

/// The response's `end`, the request's `finish` and the socket's `timeout` keep the exchange.
fn listen_response(
    c: &mut Context<'_>,
    socket: RootId,
    request: RootId,
    response: RootId,
) -> Result<(), RootedError> {
    let end = class(c, Class::ClientResponseEnd)?;
    on(c, response, "end", end)?;
    let finish = class(c, Class::ClientRequestFinish)?;
    on(c, request, "finish", finish)?;
    let timeout = class(c, Class::ClientResponseTimeout)?;
    on(c, socket, "timeout", timeout)
}

/// The response goes to the request's `response` listeners; it is drained when none takes it,
/// or the request was aborted.
fn deliver_response(
    c: &mut Context<'_>,
    request: RootId,
    response: RootId,
) -> Result<(), RootedError> {
    if truthy_member(c, request, "aborted")? || !emit(c, request, "response", &[response])? {
        call_method(c, response, "_dump", &[])?;
    }
    Ok(())
}

/// `responseKeepAlive(req)`: the socket goes back to the agent once the exchange is over.
pub(super) fn response_keep_alive(c: &mut Context<'_>, request: RootId) -> Result<(), RootedError> {
    let socket = outgoing::socket(c, request)?;
    let timeout = get(c, request, "timeoutCb")?;
    if c.truthy_rooted(timeout)? {
        let zero = c.number(0.0);
        call_method(c, socket, "setTimeout", &[zero, timeout])?;
        let null = c.null();
        put(c, request, "timeoutCb", null)?;
    }
    detach_parser_listeners(
        c,
        socket,
        &[
            ("close", Class::ClientSocketClose),
            ("error", Class::ClientSocketError),
            ("data", Class::ClientSocketData),
            ("end", Class::ClientSocketEnd),
        ],
    )?;
    let free = function(c, Member::EmitFree, "emitFreeNT", &[request])?;
    next_tick(c, free, &[])?;
    put_bool(c, request, "destroyed", true)?;
    let response = get(c, request, "res")?;
    if c.truthy_rooted(response)? {
        let null = c.null();
        put(c, response, "socket", null)?;
    }
    Ok(())
}

/// `responseOnEnd`: `this` is the response.
pub(super) fn response_end(c: &mut Context<'_>, response: RootId) -> Result<(), RootedError> {
    let request = get(c, response, "req")?;
    let socket = outgoing::socket(c, request)?;
    if c.truthy_rooted(socket)? {
        let timeout = get(c, request, "timeoutCb")?;
        if c.truthy_rooted(timeout)? {
            let listener = class(c, Class::ClientRequestTimeout)?;
            remove_listener(c, socket, "timeout", listener)?;
        }
        let listener = class(c, Class::ClientResponseTimeout)?;
        remove_listener(c, socket, "timeout", listener)?;
    }
    put_bool(c, request, "_ended", true)?;
    if !truthy_member(c, request, "shouldKeepAlive")? {
        if c.truthy_rooted(socket)? && truthy_member(c, socket, "writable")? {
            let destroy_soon = get(c, socket, "destroySoon")?;
            if c.is_callable_rooted(destroy_soon)? {
                c.call_rooted(destroy_soon, socket, &[])?;
            } else {
                call_method(c, socket, "end", &[])?;
            }
        }
    } else {
        let finished = get(c, request, "writableFinished")?;
        if c.truthy_rooted(finished)? && !truthy_member(c, response, "aborted")? {
            response_keep_alive(c, request)?;
        }
    }
    Ok(())
}

/// `requestOnFinish`: a request that keeps its socket, and has ended, hands the socket back.
pub(super) fn request_finish(c: &mut Context<'_>, request: RootId) -> Result<(), RootedError> {
    if truthy_member(c, request, "shouldKeepAlive")? && truthy_member(c, request, "_ended")? {
        response_keep_alive(c, request)?;
    }
    Ok(())
}

/// `emitFreeNT(req)`: the request closes, and its socket is freed.
pub(super) fn emit_free_nt(c: &mut Context<'_>) -> Result<(), RootedError> {
    let [request] = captured(c)?;
    put_bool(c, request, "_closed", true)?;
    emit(c, request, "close", &[])?;
    let socket = outgoing::socket(c, request)?;
    if c.truthy_rooted(socket)? {
        emit(c, socket, "free", &[])?;
    }
    Ok(())
}
