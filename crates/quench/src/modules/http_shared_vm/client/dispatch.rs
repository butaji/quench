//! The `httpClient` members, routed to the group that owns each behavior: the request's
//! lifecycle, its option setters, its socket listeners, and the ticks it schedules.

use super::connect::connection_created_nt;
use super::deferred::{defer_to_connect, deferred_call_nt, deferred_on_socket_nt};
use super::response::{emit_free_nt, request_finish, response_end};
use super::socket::{
    on_socket_tick_nt, socket_close, socket_data, socket_destroyed_nt, socket_drain, socket_end,
    socket_error,
};
use super::timers::{
    listen_on_socket, request_timeout, response_timeout, set_timeout, socket_set_timeout_nt,
};
use super::*;

/// `ClientRequest`'s member, handled by the group that owns it.
pub(crate) fn member(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let which = current::<Member>(c)?;
    request_member(c, this, args, which)
}

/// The request's lifecycle: construction, `_finish`, `abort`, `destroy` and `onSocket`.
fn request_member(c: &mut Context<'_>, this: RootId, args: &[RootId], which: Member) -> Outcome {
    match which {
        Member::Construct => construct(c, this, args).map(|_| c.undefined()),
        Member::Finish => emit(c, this, "prefinish", &[]).map(|_| c.undefined()),
        Member::ImplicitHeader => implicit_header(c, this).map(|_| c.undefined()),
        Member::Abort => abort(c, this).map(|_| c.undefined()),
        Member::Destroy => {
            let error = arg(c, args, 0);
            destroy_request(c, this, error)
        }
        Member::OnSocket => on_socket(c, this, args).map(|_| c.undefined()),
        Member::DeferToConnect
        | Member::SetTimeout
        | Member::SetNoDelay
        | Member::SetSocketKeepAlive
        | Member::ClearTimeout
        | Member::EmitAbort
        | Member::OnSocketTick
        | Member::SocketDestroyed
        | Member::SocketClose
        | Member::SocketError
        | Member::SocketEnd
        | Member::SocketData
        | Member::SocketDrain
        | Member::ResponseTimeout
        | Member::RequestTimeout
        | Member::ResponseEnd
        | Member::RequestFinish
        | Member::EmitFree
        | Member::ListenSocketTimeout
        | Member::SocketSetTimeout
        | Member::DeferredOnSocket
        | Member::DeferredCall
        | Member::ConnectionCreated => option_member(c, this, args, which),
    }
}

/// The option setters, which act on the socket once it connects, and the timers.
fn option_member(c: &mut Context<'_>, this: RootId, args: &[RootId], which: Member) -> Outcome {
    match which {
        Member::DeferToConnect => {
            let (method, values) = (arg(c, args, 0), arg(c, args, 1));
            defer_to_connect(c, this, method, values).map(|_| c.undefined())
        }
        Member::SetTimeout => {
            let (msecs, callback) = (arg(c, args, 0), arg(c, args, 1));
            set_timeout(c, this, msecs, callback)
        }
        Member::SetNoDelay => {
            let value = arg(c, args, 0);
            defer_named(c, this, "setNoDelay", &[value]).map(|_| c.undefined())
        }
        Member::SetSocketKeepAlive => {
            let (enable, delay) = (arg(c, args, 0), arg(c, args, 1));
            defer_named(c, this, "setKeepAlive", &[enable, delay]).map(|_| c.undefined())
        }
        Member::ClearTimeout => {
            let zero = c.number(0.0);
            let callback = arg(c, args, 0);
            set_timeout(c, this, zero, callback).map(|_| c.undefined())
        }
        Member::Construct
        | Member::Finish
        | Member::ImplicitHeader
        | Member::Abort
        | Member::Destroy
        | Member::OnSocket
        | Member::EmitAbort
        | Member::OnSocketTick
        | Member::SocketDestroyed
        | Member::SocketClose
        | Member::SocketError
        | Member::SocketEnd
        | Member::SocketData
        | Member::SocketDrain
        | Member::ResponseTimeout
        | Member::RequestTimeout
        | Member::ResponseEnd
        | Member::RequestFinish
        | Member::EmitFree
        | Member::ListenSocketTimeout
        | Member::SocketSetTimeout
        | Member::DeferredOnSocket
        | Member::DeferredCall
        | Member::ConnectionCreated => socket_member(c, this, args, which),
    }
}

/// The socket's and the response's listeners, which the socket and the parser fire.
fn socket_member(c: &mut Context<'_>, this: RootId, args: &[RootId], which: Member) -> Outcome {
    match which {
        Member::SocketClose => socket_close(c, this).map(|_| c.undefined()),
        Member::SocketError => {
            let error = arg(c, args, 0);
            socket_error(c, this, error).map(|_| c.undefined())
        }
        Member::SocketEnd => socket_end(c, this).map(|_| c.undefined()),
        Member::SocketData => {
            let data = arg(c, args, 0);
            socket_data(c, this, data).map(|_| c.undefined())
        }
        Member::SocketDrain => socket_drain(c, this).map(|_| c.undefined()),
        Member::ResponseTimeout => response_timeout(c, this).map(|_| c.undefined()),
        Member::RequestTimeout => request_timeout(c, this).map(|_| c.undefined()),
        Member::ResponseEnd => response_end(c, this).map(|_| c.undefined()),
        Member::RequestFinish => request_finish(c, this).map(|_| c.undefined()),
        Member::Construct
        | Member::Finish
        | Member::ImplicitHeader
        | Member::Abort
        | Member::Destroy
        | Member::OnSocket
        | Member::DeferToConnect
        | Member::SetTimeout
        | Member::SetNoDelay
        | Member::SetSocketKeepAlive
        | Member::ClearTimeout
        | Member::EmitAbort
        | Member::OnSocketTick
        | Member::SocketDestroyed
        | Member::EmitFree
        | Member::ListenSocketTimeout
        | Member::SocketSetTimeout
        | Member::DeferredOnSocket
        | Member::DeferredCall
        | Member::ConnectionCreated => tick_member(c, args, which),
    }
}

/// The ticks a request schedules, each run with the arguments it was scheduled with.
fn tick_member(c: &mut Context<'_>, args: &[RootId], which: Member) -> Outcome {
    match which {
        Member::EmitAbort => emit_abort_nt(c).map(|_| c.undefined()),
        Member::OnSocketTick => on_socket_tick_nt(c).map(|_| c.undefined()),
        Member::SocketDestroyed => socket_destroyed_nt(c, args).map(|_| c.undefined()),
        Member::EmitFree => emit_free_nt(c).map(|_| c.undefined()),
        Member::ListenSocketTimeout => {
            let socket = arg(c, args, 0);
            listen_on_socket(c, socket).map(|_| c.undefined())
        }
        Member::SocketSetTimeout => socket_set_timeout_nt(c, args).map(|_| c.undefined()),
        Member::DeferredOnSocket => deferred_on_socket_nt(c).map(|_| c.undefined()),
        Member::DeferredCall => deferred_call_nt(c).map(|_| c.undefined()),
        Member::ConnectionCreated => connection_created_nt(c, args).map(|_| c.undefined()),
        Member::Construct
        | Member::Finish
        | Member::ImplicitHeader
        | Member::Abort
        | Member::Destroy
        | Member::OnSocket
        | Member::DeferToConnect
        | Member::SetTimeout
        | Member::SetNoDelay
        | Member::SetSocketKeepAlive
        | Member::ClearTimeout
        | Member::SocketClose
        | Member::SocketError
        | Member::SocketEnd
        | Member::SocketData
        | Member::SocketDrain
        | Member::ResponseTimeout
        | Member::RequestTimeout
        | Member::ResponseEnd
        | Member::RequestFinish => unreachable!("not a client tick"),
    }
}

/// `abort()`: once, marks the request aborted, emits `abort` on the next tick, and destroys it.
fn abort(c: &mut Context<'_>, this: RootId) -> Result<(), RootedError> {
    if !truthy_member(c, this, "aborted")? {
        put_bool(c, this, "aborted", true)?;
        let abort = function(c, Member::EmitAbort, "emitAbortNT", &[this])?;
        next_tick(c, abort, &[])?;
        call_method(c, this, "destroy", &[])?;
    }
    Ok(())
}

/// `emitAbortNT(req)`.
fn emit_abort_nt(c: &mut Context<'_>) -> Result<(), RootedError> {
    let [request] = captured(c)?;
    emit(c, request, "abort", &[]).map(drop)
}

/// `destroy(error)`: the response and socket are torn down, once.
fn destroy_request(c: &mut Context<'_>, this: RootId, error: RootId) -> Outcome {
    if truthy_member(c, this, "destroyed")? {
        return Ok(this);
    }
    put_bool(c, this, "destroyed", true)?;
    let response = get(c, this, "res")?;
    if c.truthy_rooted(response)? {
        call_method(c, response, "_dump", &[])?;
    }
    put_slot(c, this, Slot::Error, error)?;
    let socket = outgoing::socket(c, this)?;
    if !is_nullish(c, socket) {
        call_method(c, socket, "destroy", &[error])?;
    }
    Ok(this)
}

/// `onSocket(socket, error)`: `onSocketNT(req, socket, err)` on the next tick.
fn on_socket(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Result<(), RootedError> {
    let (socket, error) = (arg(c, args, 0), arg(c, args, 1));
    let tick = function(
        c,
        Member::OnSocketTick,
        "onSocketNT",
        &[this, socket, error],
    )?;
    next_tick(c, tick, &[]).map(drop)
}

/// `this._deferToConnect(method, values)` for a socket method the request names.
fn defer_named(
    c: &mut Context<'_>,
    this: RootId,
    method: &str,
    values: &[RootId],
) -> Result<(), RootedError> {
    let method = c.string_rooted(method);
    let values = c.array_rooted(values)?;
    defer_to_connect(c, this, method, values)
}
