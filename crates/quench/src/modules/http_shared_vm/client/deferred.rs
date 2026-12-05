//! Socket calls a request defers until its socket is writable or connects (`_deferToConnect`).

use super::*;

/// `_deferToConnect(method, arguments_)`: a socket call once the socket is writable.
pub(super) fn defer_to_connect(
    c: &mut Context<'_>,
    this: RootId,
    method: RootId,
    values: RootId,
) -> Result<(), RootedError> {
    let socket = outgoing::socket(c, this)?;
    if !c.truthy_rooted(socket)? {
        let later = function(
            c,
            Member::DeferredOnSocket,
            "onSocket",
            &[this, method, values],
        )?;
        return once(c, this, "socket", later);
    }
    on_socket_deferred(c, this, method, values)
}

/// `_deferToConnect`'s `onSocket`: the call now if the request's socket is writable, else
/// once it connects.
fn on_socket_deferred(
    c: &mut Context<'_>,
    request: RootId,
    method: RootId,
    values: RootId,
) -> Result<(), RootedError> {
    let socket = outgoing::socket(c, request)?;
    if truthy_member(c, socket, "writable")? {
        call_socket_method(c, socket, method, values)
    } else {
        let later = function(
            c,
            Member::DeferredCall,
            "callSocketMethod",
            &[request, method, values],
        )?;
        once(c, socket, "connect", later)
    }
}

fn call_socket_method(
    c: &mut Context<'_>,
    socket: RootId,
    method: RootId,
    values: RootId,
) -> Result<(), RootedError> {
    if !c.truthy_rooted(method)? {
        return Ok(());
    }
    let function = c.get_property_rooted(socket, method)?;
    let values = if is_nullish(c, values) {
        Vec::new()
    } else {
        c.array_like_values_rooted(values)?
    };
    c.call_rooted(function, socket, &values).map(drop)
}

/// `_deferToConnect`'s `onSocket`, on its scheduled tick, over the request, method and values.
pub(super) fn deferred_on_socket_nt(c: &mut Context<'_>) -> Result<(), RootedError> {
    let [request, method, values] = captured(c)?;
    on_socket_deferred(c, request, method, values)
}

/// `callSocketMethod(socket, method, values)`, once the request's socket connects.
pub(super) fn deferred_call_nt(c: &mut Context<'_>) -> Result<(), RootedError> {
    let [request, method, values] = captured(c)?;
    let socket = outgoing::socket(c, request)?;
    call_socket_method(c, socket, method, values)
}
