//! The servers the primary shares with its workers (Node's `RoundRobinHandle`, `SharedHandle`
//! and the `queryServer` reply): each handle key's owner, the workers on it, and the
//! connections queued for a free worker.
use super::*;

/// Node's `UV_TCP_IPV6ONLY` bind flag.
const TCP_IPV6_ONLY: f64 = 1.0;

/// Node's handle key: address, port, address type and fd, plus the index for port 0.
fn server_key(c: &mut Context<'_>, message: RootId) -> Result<String, RootedError> {
    let mut parts = Vec::new();
    for name in ["address", "port", "addressType", "fd"] {
        let value = get(c, message, name)?;
        parts.push(c.to_string(value)?);
    }
    let mut key = parts.join(":");
    let port = get(c, message, "port")?;
    if number_option(c, port) == Some(0.0) {
        let index = get(c, message, "index")?;
        key.push(':');
        key.push_str(&c.to_string(index)?);
    }
    Ok(key)
}

pub(super) fn query_server(
    c: &mut Context<'_>,
    id: u32,
    worker: RootId,
    message: RootId,
) -> Result<(), RootedError> {
    let exited = get(c, worker, "exitedAfterDisconnect")?;
    if c.truthy_rooted(exited)? {
        return Ok(());
    }
    let key = server_key(c, message)?;
    let known = with_state(c, |state| {
        state
            .servers
            .get(&key)
            .map(|server| server.workers.contains(&id))
    });
    if known == Some(true) {
        return Ok(());
    }
    if known.is_none() {
        open_server(c, &key, message)?;
    }
    let message = c.retain(message)?;
    let listening = with_state(c, |state| {
        let server = state.servers.get_mut(&key).expect("server inserted above");
        server.workers.push(id);
        if server.listen == ListenState::Pending {
            server.waiting.push((id, message));
        }
        server.listen == ListenState::Listening
    });
    if listening {
        reply(c, &key, id, message, None)?;
    }
    Ok(())
}

/// Opens the server for a key no worker has asked for yet: a round-robin server while the
/// frozen policy and the address type allow it, else a shared handle.
fn open_server(c: &mut Context<'_>, key: &str, message: RootId) -> Result<(), RootedError> {
    let policy = with_state(c, |state| state.policy_frozen).unwrap_or(SCHED_RR);
    let address_type = text(c, message, "addressType")?.unwrap_or_default();
    let round_robin = policy == SCHED_RR && !address_type.starts_with("udp");
    let owner = if round_robin {
        listen_round_robin(c, key, message)?
    } else {
        shared_handle(c, message)?
    };
    let owner = c.retain(owner)?;
    let listen = if round_robin {
        ListenState::Pending
    } else {
        ListenState::Listening
    };
    with_state(c, |state| {
        state.servers.insert(
            key.to_owned(),
            SharedServer {
                owner,
                round_robin,
                workers: Vec::new(),
                waiting: Vec::new(),
                listen,
                connections: Default::default(),
                free: Default::default(),
            },
        )
    });
    Ok(())
}

/// `RoundRobinHandle`: the primary's own paused-on-connect server.
fn listen_round_robin(
    c: &mut Context<'_>,
    key: &str,
    message: RootId,
) -> Result<RootId, RootedError> {
    let net = crate::host::shared_vm::commonjs::net_module(c)?;
    let options = c.object_rooted()?;
    let yes = c.boolean(true);
    set(c, options, "pauseOnConnect", yes)?;
    let data = c.string_rooted(key);
    let on_connection = function(
        c,
        crate::host::shared_vm::operation!("clusterRoundRobinConnection"),
        "",
        data,
    )?;
    let server = call_method(c, net, "createServer", &[options, on_connection])?;
    let listen = listen_options(c, message)?;
    for (event, operation) in [
        ("listening", marked_operation!("clusterRoundRobinListening")),
        ("error", marked_operation!("clusterRoundRobinError")),
    ] {
        let listener = function(c, operation.id(), "", data)?;
        let event = c.string_rooted(event);
        call_method(c, server, "once", &[event, listener])?;
    }
    call_method(c, server, "listen", &[listen])?;
    Ok(server)
}

/// The `listen` options of a round-robin server: the worker's port, host, backlog and
/// `ipv6Only` flag.
fn listen_options(c: &mut Context<'_>, message: RootId) -> Result<RootId, RootedError> {
    let listen = c.object_rooted()?;
    let port = get(c, message, "port")?;
    set(c, listen, "port", port)?;
    let address = get(c, message, "address")?;
    if c.truthy_rooted(address)? {
        set(c, listen, "host", address)?;
    }
    let backlog = get(c, message, "backlog")?;
    set(c, listen, "backlog", backlog)?;
    let flags = get(c, message, "flags")?;
    let ipv6_only =
        number_option(c, flags).is_some_and(|flags| (flags as u32) & (TCP_IPV6_ONLY as u32) != 0);
    let ipv6_only = c.boolean(ipv6_only);
    set(c, listen, "ipv6Only", ipv6_only)?;
    Ok(listen)
}

/// `SharedHandle`: a bound TCP handle every worker listens on itself.
fn shared_handle(c: &mut Context<'_>, message: RootId) -> Result<RootId, RootedError> {
    let binding = crate::modules::tcp_binding::binding(c)?;
    let constructor = get(c, binding, "TCP")?;
    let constants = get(c, binding, "constants")?;
    let server = get(c, constants, "SERVER")?;
    let handle = c.construct_rooted(constructor, constructor, &[server])?;
    let address = get(c, message, "address")?;
    let port = get(c, message, "port")?;
    let host = if c.truthy_rooted(address)? {
        address
    } else {
        c.string_rooted("::")
    };
    let ipv6 =
        text(c, message, "addressType")?.as_deref() != Some("4") || !c.truthy_rooted(address)?;
    let status = if ipv6 {
        call_method(c, handle, "bind6", &[host, port])?
    } else {
        call_method(c, handle, "bind", &[host, port])?
    };
    if number_option(c, status).is_some_and(|status| status < 0.0) && !c.truthy_rooted(address)? {
        let any = c.string_rooted("0.0.0.0");
        call_method(c, handle, "bind", &[any, port])?;
    }
    Ok(handle)
}

pub(crate) fn round_robin_listening(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let key = c.host_function_data()?;
    let key = c.to_string(key)?;
    let waiting = with_state(c, |state| match state.servers.get_mut(&key) {
        Some(server) => {
            server.listen = ListenState::Listening;
            std::mem::take(&mut server.waiting)
        }
        None => Vec::new(),
    });
    for (worker, message) in waiting {
        reply(c, &key, worker, message, None)?;
        c.release_root(message);
    }
    Ok(c.undefined())
}

pub(crate) fn round_robin_error(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let key = c.host_function_data()?;
    let key = c.to_string(key)?;
    let error = args.first().copied().unwrap_or_else(|| c.undefined());
    let errno = get(c, error, "errno")?;
    let removed = with_state(c, |state| state.servers.remove(&key));
    if let Some(server) = removed {
        for (worker, message) in server.waiting {
            reply(c, &key, worker, message, Some(errno))?;
            c.release_root(message);
        }
        c.release_root(server.owner);
    }
    Ok(c.undefined())
}

/// The primary's answer to `queryServer`: the key, errno, and the round-robin server's
/// address or the shared listening handle.
fn reply(
    c: &mut Context<'_>,
    key: &str,
    id: u32,
    message: RootId,
    errno: Option<RootId>,
) -> Result<(), RootedError> {
    let Some(worker) = with_state(c, |state| state.workers.get(&id).copied()) else {
        return Ok(());
    };
    let (owner, round_robin) = match with_state(c, |state| {
        state
            .servers
            .get(key)
            .map(|server| (server.owner, server.round_robin))
    }) {
        Some(server) => server,
        None => (c.undefined(), true),
    };
    let null = c.null();
    let errno = errno.unwrap_or(null);
    let mut fields = reply_fields(c, key, errno, message)?;
    let process = get(c, worker, "process")?;
    let bound = c.rooted_value(errno).is_some_and(|errno| errno.is_null());
    let handle = reply_handle(c, owner, round_robin, bound, &mut fields)?;
    send(c, process, &fields, handle, None)?;
    if round_robin && bound {
        handoff(c, key, id)?;
    }
    Ok(())
}

/// The `queryServer` reply's fields: the errno, the key, the request's sequence and its data.
fn reply_fields(
    c: &mut Context<'_>,
    key: &str,
    errno: RootId,
    message: RootId,
) -> Result<Vec<(&'static str, RootId)>, RootedError> {
    let key_value = c.string_rooted(key);
    let sequence = get(c, message, "seq")?;
    let data = get(c, message, "data")?;
    Ok(vec![
        ("errno", errno),
        ("key", key_value),
        ("ack", sequence),
        ("data", data),
    ])
}

/// The handle a reply passes: the shared listening handle, or for a round-robin server none,
/// but its address as `sockname` once the listen succeeded (`bound`).
fn reply_handle(
    c: &mut Context<'_>,
    owner: RootId,
    round_robin: bool,
    bound: bool,
    fields: &mut Vec<(&'static str, RootId)>,
) -> Result<Option<RootId>, RootedError> {
    if !round_robin {
        return Ok(Some(owner));
    }
    if bound {
        let address = call_method(c, owner, "address", &[])?;
        fields.push(("sockname", address));
    }
    Ok(None)
}

/// A connection accepted by a round-robin server: queue it and wake a free worker.
pub(crate) fn round_robin_connection(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let key = c.host_function_data()?;
    let key = c.to_string(key)?;
    let socket = args.first().copied().unwrap_or_else(|| c.undefined());
    distribute(c, &key, socket)?;
    Ok(c.undefined())
}

pub(super) fn distribute(
    c: &mut Context<'_>,
    key: &str,
    socket: RootId,
) -> Result<(), RootedError> {
    let socket = c.retain(socket)?;
    let free = with_state(c, |state| {
        state.servers.get_mut(key).and_then(|server| {
            server.connections.push_back(socket);
            server.free.pop_front()
        })
    });
    if let Some(worker) = free {
        handoff(c, key, worker)?;
    }
    Ok(())
}

/// Node's `handoff`: the worker's next connection, or the worker joins the free queue.
pub(super) fn handoff(c: &mut Context<'_>, key: &str, id: u32) -> Result<(), RootedError> {
    let next = with_state(c, |state| {
        let server = state.servers.get_mut(key)?;
        if !server.workers.contains(&id) {
            return None;
        }
        match server.connections.pop_front() {
            Some(socket) => Some(socket),
            None => {
                if !server.free.contains(&id) {
                    server.free.push_back(id);
                }
                None
            }
        }
    });
    let Some(socket) = next else {
        return Ok(());
    };
    let Some(worker) = with_state(c, |state| state.workers.get(&id).copied()) else {
        return distribute(c, key, socket);
    };
    let process = get(c, worker, "process")?;
    let act = c.string_rooted("newconn");
    let key_value = c.string_rooted(key);
    let pending = Pending::Handoff {
        key: key.to_owned(),
        worker: id,
        socket,
    };
    send(
        c,
        process,
        &[("act", act), ("key", key_value)],
        Some(socket),
        Some(pending),
    )?;
    Ok(())
}

/// Node's `removeHandlesForWorker`.
pub(super) fn remove_handles(c: &mut Context<'_>, id: u32) -> Result<(), RootedError> {
    let keys = with_state(c, |state| state.servers.keys().cloned().collect::<Vec<_>>());
    for key in keys {
        remove_from_server(c, &key, id)?;
    }
    Ok(())
}

/// A worker leaves a shared server; the last one closes it and its queued connections.
pub(super) fn remove_from_server(
    c: &mut Context<'_>,
    key: &str,
    id: u32,
) -> Result<(), RootedError> {
    let closed = with_state(c, |state| {
        let server = state.servers.get_mut(key)?;
        let position = server.workers.iter().position(|worker| *worker == id)?;
        server.workers.remove(position);
        server.free.retain(|worker| *worker != id);
        if !server.workers.is_empty() {
            return None;
        }
        state.servers.remove(key)
    });
    let Some(server) = closed else {
        return Ok(());
    };
    for socket in server.connections {
        call_method(c, socket, "destroy", &[])?;
        c.release_root(socket);
    }
    call_method(c, server.owner, "close", &[])?;
    c.release_root(server.owner);
    Ok(())
}
