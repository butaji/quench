//! A parsed request on a server connection (`parserOnIncoming`): the upgrade decision, the
//! request queued on its socket, the response it is answered by, and what a request needs
//! before its `request` event (the host header, the request limit, `Expect`).

use super::socket::reset_socket_timeout;
use super::*;

/// `parserOnIncoming(server, socket, state, req, keepAlive)`.
pub(crate) fn on_incoming(
    c: &mut Context<'_>,
    socket: RootId,
    request: RootId,
    keep_alive: bool,
) -> Result<HeadOutcome, RootedError> {
    let server = get(c, socket, "server")?;
    let state = get_slot(c, socket, Slot::ConnectionState)?;
    reset_socket_timeout(c, server, socket, state)?;
    if wants_upgrade(c, server, request)? {
        return Ok(HeadOutcome::Upgrade);
    }
    queue_request(c, socket, state, request)?;
    let response = new_response(c, server, socket, state, request, keep_alive)?;
    start_exchange(c, server, socket, state, request, response)?;
    if !answer_before_event(c, server, socket, state, request, response)? {
        emit(c, server, "request", &[request, response])?;
    }
    Ok(HeadOutcome::Body)
}

/// Whether the request asks to upgrade and the server agrees: `CONNECT`, or the server's
/// `shouldUpgradeCallback` decides.
fn wants_upgrade(
    c: &mut Context<'_>,
    server: RootId,
    request: RootId,
) -> Result<bool, RootedError> {
    if !truthy_member(c, request, "upgrade")? {
        return Ok(false);
    }
    let method = get(c, request, "method")?;
    let upgrade = c.string_text(method)?.as_deref() == Some("CONNECT") || {
        let decided = call_method(c, server, "shouldUpgradeCallback", &[request])?;
        c.truthy_rooted(decided)?
    };
    put_bool(c, request, "upgrade", upgrade)?;
    Ok(upgrade)
}

/// The request joins its connection's queue; a socket whose writes back up pauses until it
/// drains.
fn queue_request(
    c: &mut Context<'_>,
    socket: RootId,
    state: RootId,
    request: RootId,
) -> Result<(), RootedError> {
    let incoming = get(c, state, STATE_INCOMING)?;
    call_method(c, incoming, "push", &[request])?;
    if !truthy_member(c, socket, "_paused")? {
        let writable = get(c, socket, "_writableState")?;
        let need_drain = !is_nullish(c, writable) && truthy_member(c, writable, "needDrain")?;
        if need_drain
            || number(c, state, STATE_OUTGOING_DATA)? >= number(c, socket, "writableHighWaterMark")?
        {
            put_bool(c, socket, "_paused", true)?;
            call_method(c, socket, "pause", &[])?;
        }
    }
    Ok(())
}

/// The response of `request`: its class (the server's, else the default), its keep-alive and
/// request limits from the server, its pending-data hook, and whether it keeps alive.
fn new_response(
    c: &mut Context<'_>,
    server: RootId,
    socket: RootId,
    state: RootId,
    request: RootId,
    keep_alive: bool,
) -> Result<RootId, RootedError> {
    let response_class = get_slot(c, server, Slot::ServerResponseClass)?;
    let response_class = if c.truthy_rooted(response_class)? {
        response_class
    } else {
        class(c, Class::ServerResponse)?
    };
    let options = c.object_rooted()?;
    let mark = get(c, socket, "writableHighWaterMark")?;
    put(c, options, "highWaterMark", mark)?;
    let reject = get(c, server, "rejectNonStandardBodyWrites")?;
    put(c, options, "rejectNonStandardBodyWrites", reject)?;
    let response = c.construct_rooted(response_class, response_class, &[request, options])?;
    let keep_alive_timeout = get(c, server, "keepAliveTimeout")?;
    put(c, response, "_keepAliveTimeout", keep_alive_timeout)?;
    let max_requests = get(c, server, "maxRequestsPerSocket")?;
    put(c, response, "_maxRequestsPerSocket", max_requests)?;
    let pending = function(
        c,
        Member::PendingData,
        "updateOutgoingData",
        &[socket, state],
    )?;
    put(c, response, "_onPendingData", pending)?;
    put_bool(c, response, "shouldKeepAlive", keep_alive)?;
    Ok(response)
}

/// The exchange starts: its diagnostics are published, the response takes the socket or queues
/// behind the response holding it, and its `finish` settles the connection.
fn start_exchange(
    c: &mut Context<'_>,
    server: RootId,
    socket: RootId,
    state: RootId,
    request: RootId,
    response: RootId,
) -> Result<(), RootedError> {
    publish_exchange(
        c,
        REQUEST_START_CHANNEL,
        &[
            ("request", request),
            ("response", response),
            ("socket", socket),
            ("server", server),
        ],
    )?;
    let owner = get(c, socket, "_httpMessage")?;
    if c.truthy_rooted(owner)? {
        let outgoing = get(c, state, STATE_OUTGOING)?;
        call_method(c, outgoing, "push", &[response])?;
    } else {
        call_method(c, response, "assignSocket", &[socket])?;
    }
    let finished = function(
        c,
        Member::ResponseFinished,
        "resOnFinish",
        &[request, response, socket, state, server],
    )?;
    on(c, response, "finish", finished)?;
    Ok(())
}

/// Answers what a request needs before its `request` event. Returns whether the request is
/// handled here, so that the event is withheld or was already emitted.
fn answer_before_event(
    c: &mut Context<'_>,
    server: RootId,
    socket: RootId,
    state: RootId,
    request: RootId,
    response: RootId,
) -> Result<bool, RootedError> {
    let major = number(c, request, "httpVersionMajor")?;
    let minor = number(c, request, "httpVersionMinor")?;
    if !(major == 1.0 && minor == 1.0) {
        return Ok(false);
    }
    let headers = get(c, request, "headers")?;
    let host = get(c, headers, "host")?;
    if truthy_member(c, server, "requireHostHeader")? && is_undefined(c, host) {
        reject_missing_host(c, response)?;
        return Ok(true);
    }
    let dropped = drop_over_limit(c, server, socket, state, request, response)?;
    let expect = get(c, headers, "expect")?;
    if dropped || is_undefined(c, expect) {
        return Ok(dropped);
    }
    answer_expectation(c, server, request, response, expect)?;
    Ok(true)
}

/// A HTTP/1.1 request without its `Host` header gets a `400` that closes the connection.
fn reject_missing_host(c: &mut Context<'_>, response: RootId) -> Result<(), RootedError> {
    let status = c.number(f64::from(STATUS_BAD_REQUEST));
    let connection = c.string_rooted("Connection");
    let close = c.string_rooted("close");
    let head = c.array_rooted(&[connection, close])?;
    call_method(c, response, "writeHead", &[status, head])?;
    call_method(c, response, "end", &[])?;
    Ok(())
}

/// Requests beyond `maxRequestsPerSocket` are dropped with a `503`. Returns whether it dropped
/// the request.
fn drop_over_limit(
    c: &mut Context<'_>,
    server: RootId,
    socket: RootId,
    state: RootId,
    request: RootId,
    response: RootId,
) -> Result<bool, RootedError> {
    let limit = number(c, server, "maxRequestsPerSocket")?;
    if limit > 0.0 {
        let count = number(c, state, STATE_REQUESTS)? + 1.0;
        put_number(c, state, STATE_REQUESTS, count)?;
        put_bool(
            c,
            response,
            "maxRequestsOnConnectionReached",
            limit <= count,
        )?;
        if limit < count {
            emit(c, server, "dropRequest", &[request, socket])?;
            let status = c.number(f64::from(STATUS_SERVICE_UNAVAILABLE));
            call_method(c, response, "writeHead", &[status])?;
            call_method(c, response, "end", &[])?;
            return Ok(true);
        }
    }
    Ok(false)
}

/// The `Expect` header: `100-continue` leads to `checkContinue`, or to the request itself after
/// a `100`; any other expectation leads to `checkExpectation`, or else to a `417`.
fn answer_expectation(
    c: &mut Context<'_>,
    server: RootId,
    request: RootId,
    response: RootId,
    expect: RootId,
) -> Result<(), RootedError> {
    if has_token(&c.to_string(expect)?, "100-continue") {
        put_bool(c, response, "_expect_continue", true)?;
        if listener_count(c, server, "checkContinue")? > 0.0 {
            emit(c, server, "checkContinue", &[request, response])?;
        } else {
            call_method(c, response, "writeContinue", &[])?;
            emit(c, server, "request", &[request, response])?;
        }
    } else if listener_count(c, server, "checkExpectation")? > 0.0 {
        emit(c, server, "checkExpectation", &[request, response])?;
    } else {
        let status = c.number(f64::from(STATUS_EXPECTATION_FAILED));
        call_method(c, response, "writeHead", &[status])?;
        call_method(c, response, "end", &[])?;
    }
    Ok(())
}

/// `clearIncoming(req)`: the parser forgets a request once it has ended.
pub(super) fn clear_incoming(c: &mut Context<'_>, request: RootId) -> Result<(), RootedError> {
    let socket = get(c, request, "socket")?;
    if is_nullish(c, socket) {
        return Ok(());
    }
    let parser = get(c, socket, "parser")?;
    if is_nullish(c, parser) {
        return Ok(());
    }
    let incoming = get(c, parser, "incoming")?;
    if c.strict_equal_rooted(incoming, request)? {
        if truthy_member(c, request, "readableEnded")? {
            let null = c.null();
            put(c, parser, "incoming", null)?;
        } else {
            let clear = function(c, Member::ClearIncoming, "clearIncoming", &[])?;
            once(c, request, "end", clear)?;
        }
    }
    Ok(())
}
