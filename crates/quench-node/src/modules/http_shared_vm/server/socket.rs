//! A server connection's socket (`connectionListenerInternal`): the listeners that parse its
//! data and end, close, drain, error and time out, and the response and pending-data hooks
//! that follow it.

use super::connections::connections_set;
use super::response::emit_close;
use super::*;

/// `connectionListenerInternal(server, socket)`: `this` is the server.
pub(crate) fn connection_listener(c: &mut Context<'_>, server: RootId, args: &[RootId]) -> Outcome {
    let socket = arg(c, args, 0);
    put(c, socket, "server", server)?;
    let timeout = get(c, server, "timeout")?;
    let setter = get(c, socket, "setTimeout")?;
    if c.truthy_rooted(timeout)? && c.is_callable_rooted(setter)? {
        c.call_rooted(setter, socket, &[timeout])?;
    }
    let parser = parsing::create(c, Kind::Request, socket, server)?;
    put(c, socket, "parser", parser)?;
    limit_header_pairs(c, server, parser)?;
    let state = connection_state(c, socket)?;
    attach_socket_listeners(c, server, socket, state)?;
    let tracked = connections_set(c, server)?;
    call_method(c, tracked, "add", &[socket])?;
    put_bool(c, socket, "_paused", false)?;
    Ok(c.undefined())
}

/// The parser's `maxHeaderPairs` is twice the server's `maxHeadersCount`, when it has one.
fn limit_header_pairs(
    c: &mut Context<'_>,
    server: RootId,
    parser: RootId,
) -> Result<(), RootedError> {
    let max_headers = get(c, server, "maxHeadersCount")?;
    if let Some(count) = c
        .rooted_value(max_headers)
        .and_then(|value| value.as_number())
    {
        put_number(
            c,
            parser,
            "maxHeaderPairs",
            count * HEADER_LINES_PER_PAIR as f64,
        )?;
    }
    Ok(())
}

/// The bookkeeping of a connection: its outgoing and incoming queues and its counters.
fn connection_state(c: &mut Context<'_>, socket: RootId) -> Result<RootId, RootedError> {
    let state = c.null_object_rooted()?;
    for name in [STATE_OUTGOING, STATE_INCOMING] {
        let list = c.array_rooted(&[])?;
        put(c, state, name, list)?;
    }
    put_number(c, state, STATE_OUTGOING_DATA, 0.0)?;
    put_number(c, state, STATE_REQUESTS, 0.0)?;
    put_bool(c, state, STATE_KEEP_ALIVE_TIMEOUT_SET, false)?;
    put_slot(c, socket, Slot::ConnectionState, state)?;
    Ok(state)
}

/// The connection's socket listeners, each over its connection's server, socket and state.
fn attach_socket_listeners(
    c: &mut Context<'_>,
    server: RootId,
    socket: RootId,
    state: RootId,
) -> Result<(), RootedError> {
    let captures = [server, socket, state];
    for ((event, field), member) in STATE_LISTENERS.into_iter().zip([
        Member::SocketData,
        Member::SocketEnd,
        Member::SocketClose,
        Member::SocketDrain,
        Member::SocketError,
        Member::SocketTimeout,
    ]) {
        let listener = function(c, member, field, &captures)?;
        put(c, state, field, listener)?;
        on(c, socket, event, listener)?;
    }
    Ok(())
}

fn remove_connection_listeners(
    c: &mut Context<'_>,
    socket: RootId,
    state: RootId,
) -> Result<(), RootedError> {
    for (event, field) in STATE_LISTENERS {
        let listener = get(c, state, field)?;
        remove_listener(c, socket, event, listener)?;
    }
    Ok(())
}

/// `onServerResponseClose`, on the socket: the response the socket carries closes.
pub(super) fn response_closed(c: &mut Context<'_>, socket: RootId) -> Result<(), RootedError> {
    let response = get(c, socket, "_httpMessage")?;
    if !is_nullish(c, response) {
        emit_close(c, response)?;
    }
    Ok(())
}

/// `socketOnData(chunk)`, captured by the socket's `data` listener.
pub(super) fn socket_data_captured(
    c: &mut Context<'_>,
    args: &[RootId],
) -> Result<(), RootedError> {
    let [server, socket, state] = captured(c)?;
    let data = arg(c, args, 0);
    socket_data(c, server, socket, state, data)
}

fn socket_data(
    c: &mut Context<'_>,
    server: RootId,
    socket: RootId,
    state: RootId,
    data: RootId,
) -> Result<(), RootedError> {
    let parser = get(c, socket, "parser")?;
    if is_nullish(c, parser) {
        return Ok(());
    }
    let executed = parsing::execute(c, parser, data)?;
    reset_socket_timeout(c, server, socket, state)?;
    match executed {
        Executed::Failed(error) => {
            put(c, error, "rawPacket", data)?;
            socket_error(c, server, socket, state, error)
        }
        Executed::Upgraded(rest) => upgrade_socket(c, server, socket, state, parser, rest),
        Executed::Consumed => Ok(()),
    }
}

/// An upgrade (or `CONNECT`) hands the socket to the server's listener, or destroys it when no
/// listener takes it.
fn upgrade_socket(
    c: &mut Context<'_>,
    server: RootId,
    socket: RootId,
    state: RootId,
    parser: RootId,
    rest: Vec<u8>,
) -> Result<(), RootedError> {
    let request = get(c, parser, "incoming")?;
    remove_connection_listeners(c, socket, state)?;
    parsing::free(c, parser, Some(request), socket)?;
    let method = get(c, request, "method")?;
    let event = if c.string_text(method)?.as_deref() == Some("CONNECT") {
        "connect"
    } else {
        "upgrade"
    };
    if listener_count(c, server, event)? > 0.0 {
        let head = crate::modules::buffer_shared_vm::from_vec(c, rest)?;
        let null = c.null();
        put(c, socket, "readableFlowing", null)?;
        emit(c, server, event, &[request, socket, head])?;
    } else {
        call_method(c, socket, "destroy", &[])?;
    }
    Ok(())
}

/// `socketOnEnd`, captured by the socket's `end` listener.
pub(super) fn socket_end_captured(c: &mut Context<'_>) -> Result<(), RootedError> {
    let [server, socket, state] = captured(c)?;
    socket_end(c, server, socket, state)
}

fn socket_end(
    c: &mut Context<'_>,
    server: RootId,
    socket: RootId,
    state: RootId,
) -> Result<(), RootedError> {
    let parser = get(c, socket, "parser")?;
    if let Some(error) = parsing::finish(c, parser)? {
        return socket_error(c, server, socket, state, error);
    }
    let outgoing = get(c, state, STATE_OUTGOING)?;
    let pending = c.array_like_values_rooted(outgoing)?;
    let response = get(c, socket, "_httpMessage")?;
    if !truthy_member(c, server, "httpAllowHalfOpen")? {
        abort_incoming(c, state)?;
        if truthy_member(c, socket, "writable")? {
            call_method(c, socket, "end", &[])?;
        }
    } else if let Some(&last) = pending.last() {
        put_bool(c, last, "_last", true)?;
    } else if c.truthy_rooted(response)? {
        put_bool(c, response, "_last", true)?;
    } else if truthy_member(c, socket, "writable")? {
        call_method(c, socket, "end", &[])?;
    }
    Ok(())
}

fn abort_incoming(c: &mut Context<'_>, state: RootId) -> Result<(), RootedError> {
    let incoming = get(c, state, STATE_INCOMING)?;
    while number(c, incoming, "length")? > 0.0 {
        let request = call_method(c, incoming, "shift", &[])?;
        let error = connection_reset(c, "aborted")?;
        call_method(c, request, "destroy", &[error])?;
    }
    Ok(())
}

/// `socketOnClose`, captured by the socket's `close` listener.
pub(super) fn socket_close_captured(c: &mut Context<'_>) -> Result<(), RootedError> {
    let [server, socket, state] = captured(c)?;
    let parser = get(c, socket, "parser")?;
    parsing::free(c, parser, None, socket)?;
    abort_incoming(c, state)?;
    let tracked = get_slot(c, server, Slot::Connections)?;
    if !is_nullish(c, tracked) {
        call_method(c, tracked, "delete", &[socket])?;
    }
    Ok(())
}

/// `socketOnDrain`, captured by the socket's `drain` listener.
pub(super) fn socket_drain_captured(c: &mut Context<'_>) -> Result<(), RootedError> {
    let [_, socket, state] = captured(c)?;
    socket_drain(c, socket, state)
}

fn socket_drain(c: &mut Context<'_>, socket: RootId, state: RootId) -> Result<(), RootedError> {
    let need_pause =
        number(c, state, STATE_OUTGOING_DATA)? > number(c, socket, "writableHighWaterMark")?;
    if truthy_member(c, socket, "_paused")? && !need_pause {
        put_bool(c, socket, "_paused", false)?;
        call_method(c, socket, "resume", &[])?;
    }
    let message = get(c, socket, "_httpMessage")?;
    if c.truthy_rooted(message)? && !truthy_member(c, message, "finished")? {
        let need = get_slot(c, message, Slot::NeedDrain)?;
        if c.truthy_rooted(need)? {
            let no = c.boolean(false);
            put_slot(c, message, Slot::NeedDrain, no)?;
            emit(c, message, "drain", &[])?;
        }
    }
    Ok(())
}

/// `updateOutgoingData(socket, state, delta)`: the outgoing bytes move by `delta`, then the
/// socket drains.
pub(super) fn pending_data(c: &mut Context<'_>, args: &[RootId]) -> Result<(), RootedError> {
    let [socket, state] = captured(c)?;
    let delta = arg(c, args, 0);
    let delta = c.to_number(delta)?;
    let data = number(c, state, STATE_OUTGOING_DATA)?;
    put_number(c, state, STATE_OUTGOING_DATA, data + delta)?;
    socket_drain(c, socket, state)
}

/// `socketOnError(e)`, captured by the socket's `error` listener.
pub(super) fn socket_error_captured(
    c: &mut Context<'_>,
    args: &[RootId],
) -> Result<(), RootedError> {
    let [server, socket, state] = captured(c)?;
    let error = arg(c, args, 0);
    socket_error(c, server, socket, state, error)
}

/// `socketOnError(e)`: `clientError`, or the closing response a client error gets.
pub(super) fn socket_error(
    c: &mut Context<'_>,
    server: RootId,
    socket: RootId,
    state: RootId,
    error: RootId,
) -> Result<(), RootedError> {
    if !is_nullish(c, state) {
        let listener = get(c, state, "onError")?;
        remove_listener(c, socket, "error", listener)?;
    }
    let nop = crate::modules::stream_shared_vm::intrinsic(c, |i| i.nop)?;
    if listener_count(c, socket, "error")? == 0.0 {
        on(c, socket, "error", nop)?;
    }
    if emit(c, server, "clientError", &[error, socket])? {
        return Ok(());
    }
    let response = get(c, socket, "_httpMessage")?;
    let unsent = !c.truthy_rooted(response)? || !truthy_member(c, response, "_headerSent")?;
    if truthy_member(c, socket, "writable")? && unsent {
        let code = get(c, error, "code")?;
        let status = match c.string_text(code)?.as_deref() {
            Some("HPE_HEADER_OVERFLOW") => STATUS_HEADER_FIELDS_TOO_LARGE,
            Some("HPE_CHUNK_EXTENSIONS_OVERFLOW") => STATUS_PAYLOAD_TOO_LARGE,
            Some(text) if text == crate::modules::codes::HTTP_REQUEST_TIMEOUT.as_str() => {
                STATUS_REQUEST_TIMEOUT
            }
            _ => STATUS_BAD_REQUEST,
        };
        let text = c.string_rooted(&closing_response(status));
        call_method(c, socket, "write", &[text])?;
    }
    call_method(c, socket, "destroy", &[error]).map(drop)
}

/// `socketOnTimeout`, captured by the socket's `timeout` listener.
pub(super) fn socket_timeout_captured(c: &mut Context<'_>) -> Result<(), RootedError> {
    let [server, socket, _] = captured(c)?;
    socket_timeout(c, server, socket)
}

fn socket_timeout(c: &mut Context<'_>, server: RootId, socket: RootId) -> Result<(), RootedError> {
    let parser = get(c, socket, "parser")?;
    let request = if is_nullish(c, parser) {
        c.null()
    } else {
        get(c, parser, "incoming")?
    };
    let request_timeout = !is_nullish(c, request)
        && !truthy_member(c, request, "complete")?
        && emit(c, request, "timeout", &[socket])?;
    let response = get(c, socket, "_httpMessage")?;
    let response_timeout = !is_nullish(c, response) && emit(c, response, "timeout", &[socket])?;
    let server_timeout = emit(c, server, "timeout", &[socket])?;
    if !request_timeout && !response_timeout && !server_timeout {
        call_method(c, socket, "destroy", &[])?;
    }
    Ok(())
}

/// The socket's keep-alive timeout is restored once a request arrives on it.
pub(super) fn reset_socket_timeout(
    c: &mut Context<'_>,
    server: RootId,
    socket: RootId,
    state: RootId,
) -> Result<(), RootedError> {
    if !truthy_member(c, state, STATE_KEEP_ALIVE_TIMEOUT_SET)? {
        return Ok(());
    }
    let timeout = get(c, server, "timeout")?;
    let timeout = if c.truthy_rooted(timeout)? {
        timeout
    } else {
        c.number(0.0)
    };
    call_method(c, socket, "setTimeout", &[timeout])?;
    put_bool(c, state, STATE_KEEP_ALIVE_TIMEOUT_SET, false)
}
