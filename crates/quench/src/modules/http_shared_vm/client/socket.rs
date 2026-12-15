//! A request's socket: the response parser it reads with, the socket's listeners, and the
//! requests destroyed along with their sockets (lib/_http_client.js `socketOnData`,
//! `socketCloseListener`, `socketErrorListener`, `socketOnEnd`, `onSocketNT`).

use super::timers::listen_socket_timeout;
use super::*;

/// Header pairs the parser allows per header count: a header is a name and a value.
const HEADER_PAIRS_PER_COUNT: f64 = 2.0;

/// `_destroy(req, err)` once a socket destroyed for a destroyed request finishes.
fn destroyed(c: &mut Context<'_>, request: RootId, error: RootId) -> Result<(), RootedError> {
    let error = if !truthy_member(c, request, "aborted")? && !c.truthy_rooted(error)? {
        connection_reset(c, "socket hang up")?
    } else {
        error
    };
    if c.truthy_rooted(error)? {
        emit(c, request, "error", &[error])?;
    }
    put_bool(c, request, "_closed", true)?;
    emit(c, request, "close", &[]).map(drop)
}

/// The socket's `destroy` callback for a destroyed request: `socketDestroyed`.
pub(super) fn socket_destroyed_nt(c: &mut Context<'_>, args: &[RootId]) -> Result<(), RootedError> {
    let [request, error] = captured(c)?;
    let mut failure = arg(c, args, 0);
    if crate::modules::stream_shared_vm::errors::has_code(
        c,
        failure,
        crate::modules::codes::STREAM_PREMATURE_CLOSE.as_str(),
    )? {
        failure = c.null();
    }
    let error = if c.truthy_rooted(failure)? {
        failure
    } else {
        error
    };
    destroyed(c, request, error)
}

/// `onSocketNT(req, socket, err)`, scheduled by `OnSocket`.
pub(super) fn on_socket_tick_nt(c: &mut Context<'_>) -> Result<(), RootedError> {
    let [request, socket, error] = captured(c)?;
    on_socket_tick(c, request, socket, error)
}

fn on_socket_tick(
    c: &mut Context<'_>,
    request: RootId,
    socket: RootId,
    error: RootId,
) -> Result<(), RootedError> {
    if truthy_member(c, request, "destroyed")? || c.truthy_rooted(error)? {
        put_bool(c, request, "destroyed", true)?;
        if c.truthy_rooted(socket)? {
            let agent = get(c, request, "agent")?;
            if !c.truthy_rooted(error)?
                && c.truthy_rooted(agent)?
                && !truthy_member(c, socket, "destroyed")?
            {
                emit(c, socket, "free", &[])?;
            } else {
                let cause = if c.truthy_rooted(error)? {
                    error
                } else {
                    get_slot(c, request, Slot::Error)?
                };
                let destroyed_socket = call_method(c, socket, "destroy", &[cause])?;
                let done = function(c, Member::SocketDestroyed, "", &[request, error])?;
                let undefined = c.undefined();
                crate::modules::stream_shared_vm::eos::eos(c, destroyed_socket, undefined, done)?;
                return Ok(());
            }
        }
        let error = if c.truthy_rooted(error)? {
            error
        } else {
            get_slot(c, request, Slot::Error)?
        };
        return destroyed(c, request, error);
    }
    tick_on_socket(c, request, socket)?;
    outgoing::flush(c, request)
}

/// `tickOnSocket(req, socket)`: the response parser and the socket listeners.
fn tick_on_socket(c: &mut Context<'_>, request: RootId, socket: RootId) -> Result<(), RootedError> {
    let parser = parsing::create(c, Kind::Response, socket, request)?;
    let method = get(c, request, "method")?;
    let head_request = c.string_text(method)?.as_deref() == Some("HEAD");
    parsing::set_head_request(c, parser, head_request)?;
    put(c, request, "socket", socket)?;
    put(c, parser, "outgoing", request)?;
    put(c, request, "parser", parser)?;
    put(c, socket, "parser", parser)?;
    put(c, socket, "_httpMessage", request)?;
    let max_headers = get(c, request, "maxHeadersCount")?;
    if let Some(count) = c
        .rooted_value(max_headers)
        .and_then(|value| value.as_number())
    {
        crate::modules::stream_shared_vm::put_number(
            c,
            parser,
            "maxHeaderPairs",
            count * HEADER_PAIRS_PER_COUNT,
        )?;
    }
    let join = get(c, request, "joinDuplicateHeaders")?;
    put(c, parser, "joinDuplicateHeaders", join)?;
    listen_socket_events(c, socket)?;
    if wants_socket_timeout(c, request)? {
        listen_socket_timeout(c, request)?;
    }
    emit(c, request, "socket", &[socket]).map(drop)
}

/// The socket's `error`, `data`, `end`, `close` and `drain` listeners, in Node's order.
fn listen_socket_events(c: &mut Context<'_>, socket: RootId) -> Result<(), RootedError> {
    for (event, listener) in [
        ("error", Class::ClientSocketError),
        ("data", Class::ClientSocketData),
        ("end", Class::ClientSocketEnd),
        ("close", Class::ClientSocketClose),
        ("drain", Class::ClientSocketDrain),
    ] {
        let listener = class(c, listener)?;
        on(c, socket, event, listener)?;
    }
    Ok(())
}

/// Whether the request's own `timeout`, or its agent's socket timeout, asks for its socket's.
fn wants_socket_timeout(c: &mut Context<'_>, request: RootId) -> Result<bool, RootedError> {
    let timeout = get(c, request, "timeout")?;
    let agent = get(c, request, "agent")?;
    let agent_timeout = if c.truthy_rooted(agent)? {
        let options = get(c, agent, "options")?;
        if c.truthy_rooted(options)? {
            get(c, options, "timeout")?
        } else {
            c.undefined()
        }
    } else {
        c.undefined()
    };
    Ok(!is_undefined(c, timeout) || c.truthy_rooted(agent_timeout)?)
}

fn hang_up(c: &mut Context<'_>, request: RootId, socket: RootId) -> Result<(), RootedError> {
    let carrier = outgoing::socket(c, request)?;
    let carrier = if c.truthy_rooted(carrier)? {
        carrier
    } else {
        socket
    };
    if !truthy_member(c, carrier, "_hadError")? {
        put_bool(c, carrier, "_hadError", true)?;
        let error = connection_reset(c, "socket hang up")?;
        emit(c, request, "error", &[error])?;
    }
    Ok(())
}

/// `socketCloseListener`: the request ends with the socket's close.
pub(super) fn socket_close(c: &mut Context<'_>, socket: RootId) -> Result<(), RootedError> {
    let request = get(c, socket, "_httpMessage")?;
    if is_nullish(c, request) {
        return Ok(());
    }
    let parser = get(c, socket, "parser")?;
    let response = get(c, request, "res")?;
    put_bool(c, request, "destroyed", true)?;
    if c.truthy_rooted(response)? {
        if !truthy_member(c, response, "complete")? {
            let error = connection_reset(c, "aborted")?;
            call_method(c, response, "destroy", &[error])?;
        }
        put_bool(c, request, "_closed", true)?;
        emit(c, request, "close", &[])?;
        if !truthy_member(c, response, "aborted")? && truthy_member(c, response, "readable")? {
            let null = c.null();
            call_method(c, response, "push", &[null])?;
        }
    } else {
        hang_up(c, request, socket)?;
        put_bool(c, request, "_closed", true)?;
        emit(c, request, "close", &[])?;
    }
    let output = get(c, request, "outputData")?;
    if c.truthy_rooted(output)? {
        crate::modules::stream_shared_vm::put_number(c, output, "length", 0.0)?;
    }
    if !is_nullish(c, parser) {
        parsing::finish(c, parser)?;
        parsing::free(c, parser, Some(request), socket)?;
    }
    Ok(())
}

/// Removes the parser's `data` and `end` listeners from the socket, or the listed ones.
pub(super) fn detach_parser_listeners(
    c: &mut Context<'_>,
    socket: RootId,
    events: &[(&str, Class)],
) -> Result<(), RootedError> {
    for &(event, listener) in events {
        let listener = class(c, listener)?;
        remove_listener(c, socket, event, listener)?;
    }
    Ok(())
}

/// `socketErrorListener`: the request errors with the socket, and the parser is freed.
pub(super) fn socket_error(
    c: &mut Context<'_>,
    socket: RootId,
    error: RootId,
) -> Result<(), RootedError> {
    let request = get(c, socket, "_httpMessage")?;
    if c.truthy_rooted(request)? {
        let carrier = outgoing::socket(c, request)?;
        let carrier = if c.truthy_rooted(carrier)? {
            carrier
        } else {
            socket
        };
        put_bool(c, carrier, "_hadError", true)?;
        emit(c, request, "error", &[error])?;
    }
    let parser = get(c, socket, "parser")?;
    if !is_nullish(c, parser) {
        parsing::finish(c, parser)?;
        let request = if c.truthy_rooted(request)? {
            Some(request)
        } else {
            None
        };
        parsing::free(c, parser, request, socket)?;
    }
    detach_parser_listeners(
        c,
        socket,
        &[
            ("data", Class::ClientSocketData),
            ("end", Class::ClientSocketEnd),
        ],
    )?;
    call_method(c, socket, "destroy", &[]).map(drop)
}

/// `socketOnEnd`: the socket's end hangs up a request still waiting for its response.
pub(super) fn socket_end(c: &mut Context<'_>, socket: RootId) -> Result<(), RootedError> {
    let request = get(c, socket, "_httpMessage")?;
    let parser = get(c, socket, "parser")?;
    if c.truthy_rooted(request)? {
        let response = get(c, request, "res")?;
        if !c.truthy_rooted(response)? {
            hang_up(c, request, socket)?;
        }
    }
    if !is_nullish(c, parser) {
        parsing::finish(c, parser)?;
        let request = if c.truthy_rooted(request)? {
            Some(request)
        } else {
            None
        };
        parsing::free(c, parser, request, socket)?;
    }
    call_method(c, socket, "destroy", &[]).map(drop)
}

/// `ondrain` on the socket: the request's message emits `drain` once it was waiting for it.
pub(super) fn socket_drain(c: &mut Context<'_>, socket: RootId) -> Result<(), RootedError> {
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

/// `socketOnData`: the socket's bytes go to the response parser, and its outcome is acted on.
pub(super) fn socket_data(
    c: &mut Context<'_>,
    socket: RootId,
    data: RootId,
) -> Result<(), RootedError> {
    let request = get(c, socket, "_httpMessage")?;
    let parser = get(c, socket, "parser")?;
    if is_nullish(c, parser) {
        return Ok(());
    }
    match parsing::execute(c, parser, data)? {
        Executed::Failed(error) => parse_failed(c, socket, request, parser, data, error),
        Executed::Upgraded(rest) => parse_upgraded(c, socket, request, parser, rest),
        Executed::Consumed => parse_consumed(c, socket, request, parser),
    }
}

/// A parse error: the parser is freed, the socket destroyed, and the request errors.
fn parse_failed(
    c: &mut Context<'_>,
    socket: RootId,
    request: RootId,
    parser: RootId,
    data: RootId,
    error: RootId,
) -> Result<(), RootedError> {
    put(c, error, "rawPacket", data)?;
    parsing::free(c, parser, Some(request), socket)?;
    detach_parser_listeners(
        c,
        socket,
        &[
            ("data", Class::ClientSocketData),
            ("end", Class::ClientSocketEnd),
        ],
    )?;
    call_method(c, socket, "destroy", &[])?;
    put_bool(c, socket, "_hadError", true)?;
    emit(c, request, "error", &[error]).map(drop)
}

/// An upgrade or CONNECT: the socket's rest goes to the request's listener, else the socket is
/// destroyed.
fn parse_upgraded(
    c: &mut Context<'_>,
    socket: RootId,
    request: RootId,
    parser: RootId,
    rest: Vec<u8>,
) -> Result<(), RootedError> {
    let response = get(c, parser, "incoming")?;
    put(c, request, "res", response)?;
    detach_parser_listeners(
        c,
        socket,
        &[
            ("data", Class::ClientSocketData),
            ("end", Class::ClientSocketEnd),
            ("drain", Class::ClientSocketDrain),
            ("timeout", Class::ClientRequestTimeout),
            ("timeout", Class::ClientResponseTimeout),
        ],
    )?;
    parsing::finish(c, parser)?;
    parsing::free(c, parser, Some(request), socket)?;
    let head = crate::modules::buffer_shared_vm::from_vec(c, rest)?;
    let method = get(c, request, "method")?;
    let event = if c.string_text(method)?.as_deref() == Some("CONNECT") {
        "connect"
    } else {
        "upgrade"
    };
    if listener_count(c, request, event)? > 0.0 {
        hand_off_upgrade(c, socket, request, event, response, head)
    } else {
        call_method(c, socket, "destroy", &[]).map(drop)
    }
}

/// The upgraded socket leaves its agent and goes to the request's `upgrade` or `connect`
/// listener.
fn hand_off_upgrade(
    c: &mut Context<'_>,
    socket: RootId,
    request: RootId,
    event: &str,
    response: RootId,
    head: RootId,
) -> Result<(), RootedError> {
    put_bool(c, request, "upgradeOrConnect", true)?;
    emit(c, socket, "agentRemove", &[])?;
    detach_parser_listeners(
        c,
        socket,
        &[
            ("close", Class::ClientSocketClose),
            ("error", Class::ClientSocketError),
        ],
    )?;
    let null = c.null();
    put(c, socket, "_httpMessage", null)?;
    put(c, socket, "readableFlowing", null)?;
    emit(c, request, event, &[response, socket, head])?;
    put_bool(c, request, "destroyed", true)?;
    put_bool(c, request, "_closed", true)?;
    emit(c, request, "close", &[]).map(drop)
}

/// A chunk the parser consumed: a complete, non-informational response releases the socket's
/// parser.
fn parse_consumed(
    c: &mut Context<'_>,
    socket: RootId,
    request: RootId,
    parser: RootId,
) -> Result<(), RootedError> {
    let response = get(c, parser, "incoming")?;
    if c.truthy_rooted(response)? && truthy_member(c, response, "complete")? {
        let status = number(c, response, "statusCode")?;
        if !is_informational(status as u16) {
            detach_parser_listeners(
                c,
                socket,
                &[
                    ("data", Class::ClientSocketData),
                    ("end", Class::ClientSocketEnd),
                    ("drain", Class::ClientSocketDrain),
                ],
            )?;
            parsing::free(c, parser, Some(request), socket)?;
        }
    }
    Ok(())
}
