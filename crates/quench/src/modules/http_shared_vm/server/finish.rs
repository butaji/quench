//! The end of a server response (`resOnFinish`): the exchange's finish event, the request's
//! leftovers, and what the connection does next: the next pipelined response takes the socket,
//! the connection idles under its keep-alive timeout, or it ends.

use super::*;

/// `resOnFinish` captured by the response's `finish` listener.
pub(super) fn finished_captured(c: &mut Context<'_>) -> Result<(), RootedError> {
    let [request, response, socket, state, server] = captured(c)?;
    response_finished(c, request, response, socket, state, server)
}

/// `resOnFinish(req, res, socket, state, server)`: the next pipelined response gets the socket,
/// or the connection idles or closes.
fn response_finished(
    c: &mut Context<'_>,
    request: RootId,
    response: RootId,
    socket: RootId,
    state: RootId,
    server: RootId,
) -> Result<(), RootedError> {
    finish_exchange(c, request, response, socket, state, server)?;
    let outgoing = get(c, state, STATE_OUTGOING)?;
    if truthy_member(c, response, "_last")? {
        end_socket(c, socket)
    } else if number(c, outgoing, "length")? == 0.0 {
        idle_socket(c, server, socket, state)
    } else {
        assign_next(c, outgoing, socket)
    }
}

/// The exchange's finish event, the request's unread body dumped, the response detached from
/// the socket, and its `close` on the next tick.
fn finish_exchange(
    c: &mut Context<'_>,
    request: RootId,
    response: RootId,
    socket: RootId,
    state: RootId,
    server: RootId,
) -> Result<(), RootedError> {
    publish_exchange(
        c,
        RESPONSE_FINISH_CHANNEL,
        &[
            ("request", request),
            ("response", response),
            ("socket", socket),
            ("server", server),
        ],
    )?;
    let incoming = get(c, state, STATE_INCOMING)?;
    call_method(c, incoming, "shift", &[])?;
    let readable = get(c, request, "_readableState")?;
    if !truthy_member(c, request, "_consuming")? && !truthy_member(c, readable, "resumeScheduled")?
    {
        call_method(c, request, "_dump", &[])?;
    }
    call_method(c, response, "detachSocket", &[socket])?;
    clear_incoming(c, request)?;
    let close = function(c, Member::EmitClose, "emitCloseNT", &[response])?;
    next_tick(c, close, &[])
}

/// The last response ends the connection: `destroySoon` where the socket has it, else `end`.
fn end_socket(c: &mut Context<'_>, socket: RootId) -> Result<(), RootedError> {
    let destroy_soon = get(c, socket, "destroySoon")?;
    if c.is_callable_rooted(destroy_soon)? {
        call_method(c, socket, "destroySoon", &[])?;
    } else {
        call_method(c, socket, "end", &[])?;
    }
    Ok(())
}

/// The connection idles: its socket times out after the keep-alive timeout plus its buffer.
fn idle_socket(
    c: &mut Context<'_>,
    server: RootId,
    socket: RootId,
    state: RootId,
) -> Result<(), RootedError> {
    let keep_alive = finite_or(number(c, server, "keepAliveTimeout")?, 0.0);
    let setter = get(c, socket, "setTimeout")?;
    if keep_alive > 0.0 && c.is_callable_rooted(setter)? {
        let buffer = finite_or(
            number(c, server, "keepAliveTimeoutBuffer")?,
            DEFAULT_KEEP_ALIVE_TIMEOUT_BUFFER,
        );
        let timeout = c.number(keep_alive + buffer);
        call_method(c, socket, "setTimeout", &[timeout])?;
        put_bool(c, state, STATE_KEEP_ALIVE_TIMEOUT_SET, true)?;
    }
    Ok(())
}

/// A keep-alive duration: a finite, non-negative `value`, else `fallback`.
fn finite_or(value: f64, fallback: f64) -> f64 {
    if value.is_finite() && value >= 0.0 {
        value
    } else {
        fallback
    }
}

/// The next pipelined response takes the socket.
fn assign_next(c: &mut Context<'_>, outgoing: RootId, socket: RootId) -> Result<(), RootedError> {
    let next = call_method(c, outgoing, "shift", &[])?;
    if c.truthy_rooted(next)? {
        call_method(c, next, "assignSocket", &[socket])?;
    }
    Ok(())
}
