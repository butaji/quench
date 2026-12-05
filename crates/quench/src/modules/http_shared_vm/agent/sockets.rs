//! The socket lifecycle of an agent: a socket's listeners move it between the in-use and free
//! pools, and a waiting request takes it when it frees up.

use super::Member;
use super::pools::{agent_name, delete, pool, pooled};
use crate::modules::http_shared_vm::{Class, Slot, captured, class, function, get_slot, put_slot};
use crate::modules::js::{Context, Outcome, arg, call_method, get, is_nullish, is_undefined, put};
use crate::modules::net_socket_options::MILLISECONDS_PER_SECOND;
use crate::modules::stream_shared_vm::{
    emit, number, on, once, put_bool, put_number, remove_listener, truthy_member,
};
use quench_runtime::{RootId, RootedError};

/// The events `installListeners` listens to, in the order its listeners are kept.
const AGENT_EVENTS: [&str; 4] = ["free", "close", "timeout", "agentRemove"];

/// `installListeners(agent, socket, options)`: the socket's bookkeeping listeners, and the
/// agent's keylog forwarder once something listens for `keylog`.
fn install_listeners(
    c: &mut Context<'_>,
    agent: RootId,
    socket: RootId,
    options: RootId,
) -> Result<(), RootedError> {
    let captures = [agent, socket, options];
    let mut listeners = Vec::with_capacity(AGENT_EVENTS.len());
    for (event, member) in AGENT_EVENTS.into_iter().zip([
        Member::SocketFree,
        Member::SocketClose,
        Member::SocketTimeout,
        Member::SocketRemove,
    ]) {
        let listener = function(c, member, "", &captures)?;
        on(c, socket, event, listener)?;
        listeners.push(listener);
    }
    let listeners = c.array_rooted(&listeners)?;
    put_slot(c, socket, Slot::AgentListeners, listeners)?;
    let forward = get_slot(c, agent, Slot::OnKeylog)?;
    if c.truthy_rooted(forward)? {
        on(c, socket, "keylog", forward)?;
    }
    Ok(())
}

/// `maybeEnableKeylog(eventName)`: from the first `keylog` listener on, every socket of
/// the agent forwards its key log lines as `agent.emit('keylog', line, socket)`.
pub(super) fn maybe_enable_keylog(
    c: &mut Context<'_>,
    agent: RootId,
    event: RootId,
) -> Result<(), RootedError> {
    let enabled = get_slot(c, agent, Slot::OnKeylog)?;
    if c.string_text(event)?.as_deref() != Some("keylog") || c.truthy_rooted(enabled)? {
        return Ok(());
    }
    let forward = function(c, Member::OnKeylog, "onkeylog", &[agent])?;
    put_slot(c, agent, Slot::OnKeylog, forward)?;
    let sockets = get(c, agent, "sockets")?;
    for name in c.enumerable_own_keys_rooted(sockets, true, false)? {
        let list = c.get_property_rooted(sockets, name)?;
        for socket in c.array_like_values_rooted(list)? {
            on(c, socket, "keylog", forward)?;
        }
    }
    Ok(())
}

/// `setRequestSocket(agent, req, socket)`.
pub(super) fn set_request_socket(
    c: &mut Context<'_>,
    agent: RootId,
    request: RootId,
    socket: RootId,
) -> Result<(), RootedError> {
    call_method(c, request, "onSocket", &[socket])?;
    let options = get(c, agent, "options")?;
    let agent_timeout = get(c, options, "timeout")?;
    let agent_timeout = c
        .rooted_value(agent_timeout)
        .and_then(|value| value.as_number())
        .unwrap_or(0.0);
    let timeout = get(c, request, "timeout")?;
    if is_undefined(c, timeout)
        || c.rooted_value(timeout).and_then(|value| value.as_number()) == Some(agent_timeout)
    {
        return Ok(());
    }
    call_method(c, socket, "setTimeout", &[timeout]).map(drop)
}

/// The agent's `free` listener: a waiting request takes the socket, or it idles in the
/// free pool, or it is destroyed.
pub(super) fn on_free(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let (socket, options) = (arg(c, args, 0), arg(c, args, 1));
    let name = agent_name(c, this, options)?;
    if !truthy_member(c, socket, "writable")? {
        call_method(c, socket, "destroy", &[])?;
        return Ok(c.undefined());
    }
    let requests = get(c, this, "requests")?;
    let waiting = get(c, requests, &name)?;
    if c.truthy_rooted(waiting)? && number(c, waiting, "length")? > 0.0 {
        serve_waiting(c, this, requests, waiting, &name, socket)?;
        return Ok(c.undefined());
    }
    if !reusable(c, this, socket)? {
        call_method(c, socket, "destroy", &[])?;
        return Ok(c.undefined());
    }
    let free_pools = get(c, this, "freeSockets")?;
    if !may_idle(c, this, socket, free_pools, &name)? {
        call_method(c, socket, "destroy", &[])?;
        return Ok(c.undefined());
    }
    let free = pool(c, free_pools, &name)?;
    let null = c.null();
    put(c, socket, "_httpMessage", null)?;
    call_method(c, this, "removeSocket", &[socket, options])?;
    let listener = class(c, Class::FreeSocketError)?;
    once(c, socket, "error", listener)?;
    call_method(c, free, "push", &[socket])?;
    Ok(c.undefined())
}

/// A waiting request takes a freed socket; the origin's queue is deleted once it empties.
fn serve_waiting(
    c: &mut Context<'_>,
    this: RootId,
    requests: RootId,
    waiting: RootId,
    name: &str,
    socket: RootId,
) -> Result<(), RootedError> {
    let request = call_method(c, waiting, "shift", &[])?;
    set_request_socket(c, this, request, socket)?;
    if number(c, waiting, "length")? == 0.0 {
        delete(c, requests, name)?;
    }
    Ok(())
}

/// Whether the socket's request lets its connection stay open for reuse.
fn reusable(c: &mut Context<'_>, this: RootId, socket: RootId) -> Result<bool, RootedError> {
    let request = get(c, socket, "_httpMessage")?;
    Ok(c.truthy_rooted(request)?
        && truthy_member(c, request, "shouldKeepAlive")?
        && truthy_member(c, this, "keepAlive")?)
}

/// Whether an idle socket of `name` may join the free pool: the pools are under their limits
/// and the socket can be kept alive.
fn may_idle(
    c: &mut Context<'_>,
    this: RootId,
    socket: RootId,
    free_pools: RootId,
    name: &str,
) -> Result<bool, RootedError> {
    let existing = get(c, free_pools, name)?;
    let free_length = if c.truthy_rooted(existing)? {
        number(c, existing, "length")?
    } else {
        0.0
    };
    let sockets = get(c, this, "sockets")?;
    let in_use = get(c, sockets, name)?;
    let in_use_length = if c.truthy_rooted(in_use)? {
        number(c, in_use, "length")?
    } else {
        0.0
    };
    let count = free_length + in_use_length;
    let over = number(c, this, "totalSocketCount")? > number(c, this, "maxTotalSockets")?
        || count > number(c, this, "maxSockets")?
        || free_length >= number(c, this, "maxFreeSockets")?;
    if over {
        return Ok(false);
    }
    let alive = call_method(c, this, "keepSocketAlive", &[socket])?;
    c.truthy_rooted(alive)
}

/// `keepSocketAlive(socket)`: keeps the socket alive and times it out as the agent and the
/// server's `Keep-Alive` hint allow. Returns whether the socket may still be reused.
pub(super) fn keep_socket_alive(
    c: &mut Context<'_>,
    this: RootId,
    socket: RootId,
) -> Result<bool, RootedError> {
    let yes = c.boolean(true);
    let delay = get(c, this, "keepAliveMsecs")?;
    call_method(c, socket, "setKeepAlive", &[yes, delay])?;
    call_method(c, socket, "unref", &[])?;
    let options = get(c, this, "options")?;
    let timeout =
        number(c, options, "timeout").map(|value| if value.is_nan() { 0.0 } else { value })?;
    let (alive, timeout) = server_hint(c, this, socket, timeout)?;
    let current = get(c, socket, "timeout")?;
    let current = c.rooted_value(current).and_then(|value| value.as_number());
    if current != Some(timeout) {
        let timeout = c.number(timeout);
        call_method(c, socket, "setTimeout", &[timeout])?;
    }
    Ok(alive)
}

/// The reuse and timeout the `Keep-Alive: timeout=N` hint of the socket's response allows,
/// given the agent's `timeout`.
fn server_hint(
    c: &mut Context<'_>,
    this: RootId,
    socket: RootId,
    timeout: f64,
) -> Result<(bool, f64), RootedError> {
    let request = get(c, socket, "_httpMessage")?;
    let response = if c.truthy_rooted(request)? {
        get(c, request, "res")?
    } else {
        c.undefined()
    };
    if !c.truthy_rooted(response)? {
        return Ok((true, timeout));
    }
    let headers = get(c, response, "headers")?;
    let hint = get(c, headers, "keep-alive")?;
    if !c.truthy_rooted(hint)? {
        return Ok((true, timeout));
    }
    let hint = c.to_string(hint)?;
    let Some(seconds) = keep_alive_seconds(&hint) else {
        return Ok((true, timeout));
    };
    let buffer = number(c, this, "agentKeepAliveTimeoutBuffer")?;
    let server = (seconds * MILLISECONDS_PER_SECOND - buffer).max(0.0);
    if server == 0.0 {
        Ok((false, timeout))
    } else if server < timeout {
        Ok((true, server))
    } else {
        Ok((true, timeout))
    }
}

/// The seconds of a `timeout=N` keep-alive hint.
fn keep_alive_seconds(hint: &str) -> Option<f64> {
    hint.strip_prefix("timeout=")
        .map(|rest| {
            rest.chars()
                .take_while(char::is_ascii_digit)
                .collect::<String>()
        })
        .filter(|digits| !digits.is_empty())
        .and_then(|digits| digits.parse::<f64>().ok())
}

/// `createSocket`'s `oncreate`, called at most once: the socket joins its origin's pool.
pub(super) fn socket_created(c: &mut Context<'_>, args: &[RootId]) -> Outcome {
    let [agent, name, options, callback, called] = captured(c)?;
    if truthy_member(c, called, "0")? {
        return Ok(c.undefined());
    }
    put_bool(c, called, "0", true)?;
    let (error, socket) = (arg(c, args, 0), arg(c, args, 1));
    let undefined = c.undefined();
    if c.truthy_rooted(error)? {
        return c.call_rooted(callback, undefined, &[error]);
    }
    let sockets = get(c, agent, "sockets")?;
    let name_text = c.to_string(name)?;
    let pool = pool(c, sockets, &name_text)?;
    call_method(c, pool, "push", &[socket])?;
    let total = number(c, agent, "totalSocketCount")?;
    put_number(c, agent, "totalSocketCount", total + 1.0)?;
    install_listeners(c, agent, socket, options)?;
    let null = c.null();
    c.call_rooted(callback, undefined, &[null, socket])
}

/// `addRequest`'s `AssignCreated` callback of `createSocket`.
pub(super) fn assign_created(c: &mut Context<'_>, args: &[RootId]) -> Outcome {
    let [agent, request] = captured(c)?;
    let (error, socket) = (arg(c, args, 0), arg(c, args, 1));
    if c.truthy_rooted(error)? {
        call_method(c, request, "onSocket", &[socket, error])?;
    } else {
        set_request_socket(c, agent, request, socket)?;
    }
    Ok(c.undefined())
}

/// `removeSocket`'s `FreeCreated` callback of `createSocket`.
pub(super) fn free_created(c: &mut Context<'_>, args: &[RootId]) -> Outcome {
    let [request] = captured(c)?;
    let (error, socket) = (arg(c, args, 0), arg(c, args, 1));
    if c.truthy_rooted(error)? {
        call_method(c, request, "onSocket", &[socket, error])?;
    } else {
        emit(c, socket, "free", &[])?;
    }
    Ok(c.undefined())
}

/// `freeSocketErrorListener`, on an idle socket: destroys it and tells the agent it left.
pub(super) fn free_socket_error(c: &mut Context<'_>, this: RootId) -> Outcome {
    call_method(c, this, "destroy", &[])?;
    emit(c, this, "agentRemove", &[])?;
    Ok(c.undefined())
}

/// The socket's `free` listener: the agent emits `free` for it.
pub(super) fn socket_free(c: &mut Context<'_>) -> Outcome {
    let [agent, socket, options] = captured(c)?;
    emit(c, agent, "free", &[socket, options])?;
    Ok(c.undefined())
}

/// The socket's `close` listener: the socket leaves the agent's count and its pools.
pub(super) fn socket_close(c: &mut Context<'_>) -> Outcome {
    let [agent, socket, options] = captured(c)?;
    let total = number(c, agent, "totalSocketCount")?;
    put_number(c, agent, "totalSocketCount", total - 1.0)?;
    call_method(c, agent, "removeSocket", &[socket, options])?;
    Ok(c.undefined())
}

/// The socket's `timeout` listener: destroys the socket while it is idle.
pub(super) fn socket_timeout(c: &mut Context<'_>) -> Outcome {
    let [agent, socket, _] = captured(c)?;
    let free = get(c, agent, "freeSockets")?;
    let idle = pooled(c, free)?;
    for candidate in idle {
        if c.strict_equal_rooted(candidate, socket)? {
            return call_method(c, socket, "destroy", &[]);
        }
    }
    Ok(c.undefined())
}

/// The socket's `agentRemove` listener: leaves the agent and drops the socket's listeners.
pub(super) fn socket_remove(c: &mut Context<'_>) -> Outcome {
    let [agent, socket, options] = captured(c)?;
    let total = number(c, agent, "totalSocketCount")?;
    put_number(c, agent, "totalSocketCount", total - 1.0)?;
    call_method(c, agent, "removeSocket", &[socket, options])?;
    let listeners = get_slot(c, socket, Slot::AgentListeners)?;
    if !is_nullish(c, listeners) {
        for (index, event) in AGENT_EVENTS.iter().enumerate() {
            let listener = get(c, listeners, &index.to_string())?;
            remove_listener(c, socket, event, listener)?;
        }
    }
    Ok(c.undefined())
}

/// `ReuseSocket`: a free socket a request takes over stops listening for errors while idle.
pub(super) fn reuse_socket(c: &mut Context<'_>, socket: RootId, request: RootId) -> Outcome {
    let listener = class(c, Class::FreeSocketError)?;
    remove_listener(c, socket, "error", listener)?;
    put_bool(c, request, "reusedSocket", true)?;
    call_method(c, socket, "ref", &[])?;
    Ok(c.undefined())
}

/// The `keylog` forwarder of an agent: emits `keylog` on the agent for each socket line.
pub(super) fn on_keylog(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let [agent] = captured(c)?;
    let line = arg(c, args, 0);
    emit(c, agent, "keylog", &[line, this])?;
    Ok(c.undefined())
}
