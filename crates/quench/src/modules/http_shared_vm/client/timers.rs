//! A request's timers (lib/_http_client.js `setTimeout`, `listenSocketTimeout`): the socket's
//! idle timeout follows the request's, and a `timeout` event reaches the request and response.

use super::*;
use crate::modules::node_errors_shared_vm::{ErrorClass, throw_coded};

/// `getTimerDuration(msecs, name)`.
pub(super) fn timer_duration(
    c: &mut Context<'_>,
    msecs: RootId,
    name: &str,
) -> Result<f64, RootedError> {
    let Some(value) = c.rooted_value(msecs).and_then(|value| value.as_number()) else {
        return Err(
            match crate::modules::util_shared_vm::argument_type_error(c, msecs, name, "number") {
                Ok(error) | Err(error) => error,
            },
        );
    };
    if value < 0.0 || !value.is_finite() {
        let received = crate::modules::util_shared_vm::range_error_received(c, msecs)?;
        return Err(throw_coded(
            c,
            ErrorClass::RangeError,
            crate::modules::codes::OUT_OF_RANGE,
            &format!(
                "The value of \"{name}\" is out of range. It must be a non-negative finite number. Received {received}"
            ),
        ));
    }
    Ok(value.min(crate::modules::timers_shared_vm::MAX_TIMER_DELAY_MS as f64))
}

/// `listenSocketTimeout(req)`: the request's `timeout` follows its socket's.
pub(super) fn listen_socket_timeout(
    c: &mut Context<'_>,
    request: RootId,
) -> Result<(), RootedError> {
    if truthy_member(c, request, "timeoutCb")? {
        return Ok(());
    }
    let listener = class(c, Class::ClientRequestTimeout)?;
    put(c, request, "timeoutCb", listener)?;
    let socket = outgoing::socket(c, request)?;
    if c.truthy_rooted(socket)? {
        once(c, socket, "timeout", listener)
    } else {
        let on_socket = function(c, Member::ListenSocketTimeout, "", &[])?;
        on(c, request, "socket", on_socket)
    }
}

/// `listenSocketTimeout`'s `socket` listener: the request's timeout listener on the socket.
pub(super) fn listen_on_socket(c: &mut Context<'_>, socket: RootId) -> Result<(), RootedError> {
    let listener = class(c, Class::ClientRequestTimeout)?;
    once(c, socket, "timeout", listener)
}

fn set_socket_timeout(
    c: &mut Context<'_>,
    socket: RootId,
    msecs: RootId,
) -> Result<(), RootedError> {
    if truthy_member(c, socket, "connecting")? {
        let later = function(c, Member::SocketSetTimeout, "", &[msecs, socket])?;
        once(c, socket, "connect", later)
    } else {
        call_method(c, socket, "setTimeout", &[msecs]).map(drop)
    }
}

/// `setSocketTimeout(sock, msecs)`, once a socket is assigned or connects.
pub(super) fn socket_set_timeout_nt(
    c: &mut Context<'_>,
    args: &[RootId],
) -> Result<(), RootedError> {
    let [msecs, known] = captured(c)?;
    let socket = if is_undefined(c, known) {
        arg(c, args, 0)
    } else {
        known
    };
    set_socket_timeout(c, socket, msecs)
}

/// `setTimeout(msecs, callback)`: the request's own timer, which its socket's follows.
pub(super) fn set_timeout(
    c: &mut Context<'_>,
    this: RootId,
    msecs: RootId,
    callback: RootId,
) -> Outcome {
    if truthy_member(c, this, "_ended")? {
        return Ok(this);
    }
    listen_socket_timeout(c, this)?;
    let duration = timer_duration(c, msecs, "msecs")?;
    let msecs = c.number(duration);
    if c.truthy_rooted(callback)? {
        once(c, this, "timeout", callback)?;
    }
    let socket = outgoing::socket(c, this)?;
    if c.truthy_rooted(socket)? {
        set_socket_timeout(c, socket, msecs)?;
    } else {
        let undefined = c.undefined();
        let later = function(c, Member::SocketSetTimeout, "", &[msecs, undefined])?;
        once(c, this, "socket", later)?;
    }
    Ok(this)
}

/// `emitRequestTimeout`, on the socket: the request's `timeout`.
pub(super) fn request_timeout(c: &mut Context<'_>, socket: RootId) -> Result<(), RootedError> {
    let request = get(c, socket, "_httpMessage")?;
    if c.truthy_rooted(request)? {
        emit(c, request, "timeout", &[])?;
    }
    Ok(())
}

/// `responseOnTimeout`, on the socket: the response's `timeout`, when a response is in flight.
pub(super) fn response_timeout(c: &mut Context<'_>, socket: RootId) -> Result<(), RootedError> {
    let request = get(c, socket, "_httpMessage")?;
    if c.truthy_rooted(request)? {
        let response = get(c, request, "res")?;
        if c.truthy_rooted(response)? {
            emit(c, response, "timeout", &[])?;
        }
    }
    Ok(())
}
