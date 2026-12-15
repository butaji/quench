//! The agent's pools: the sockets per origin name, the requests waiting for one, and the
//! requests, socket creation and removal that move sockets between them.

use super::sockets::set_request_socket;
use super::{Member, SCHEDULINGS};
use crate::modules::http_shared_vm::{Class, Slot, class, function, get_slot, put_slot};
use crate::modules::js::{
    Context, Outcome, call_method, first_args, get, is_nullish, is_string, is_undefined, put,
};
use crate::modules::stream_shared_vm::{number, truthy_member};
use quench_runtime::{RootId, RootedError};

/// The `family` values a `getName` origin spells out: IPv4 and IPv6.
const IP_FAMILIES: [f64; 2] = [4.0, 6.0];

/// `getName(options)`: the origin a socket serves.
pub(super) fn name_of(c: &mut Context<'_>, options: RootId) -> Result<String, RootedError> {
    if is_nullish(c, options) {
        return Ok("localhost::".to_owned());
    }
    let host = get(c, options, "host")?;
    let mut name = if c.truthy_rooted(host)? {
        c.to_string(host)?
    } else {
        "localhost".to_owned()
    };
    name.push(':');
    let port = get(c, options, "port")?;
    if c.truthy_rooted(port)? {
        name.push_str(&c.to_string(port)?);
    }
    name.push(':');
    let local = get(c, options, "localAddress")?;
    if c.truthy_rooted(local)? {
        name.push_str(&c.to_string(local)?);
    }
    let family = get(c, options, "family")?;
    let family = c
        .rooted_value(family)
        .and_then(|value| value.as_number())
        .filter(|family| IP_FAMILIES.contains(family));
    if let Some(family) = family {
        name.push_str(&format!(":{family}"));
    }
    let socket_path = get(c, options, "socketPath")?;
    if c.truthy_rooted(socket_path)? {
        name.push_str(&format!(":{}", c.to_string(socket_path)?));
    }
    Ok(name)
}

pub(super) fn agent_name(
    c: &mut Context<'_>,
    agent: RootId,
    options: RootId,
) -> Result<String, RootedError> {
    let name = call_method(c, agent, "getName", &[options])?;
    c.to_string(name)
}

/// `pools[name]`, created empty when absent.
pub(super) fn pool(c: &mut Context<'_>, pools: RootId, name: &str) -> Outcome {
    let existing = get(c, pools, name)?;
    if c.truthy_rooted(existing)? {
        return Ok(existing);
    }
    let created = c.array_rooted(&[])?;
    put(c, pools, name, created)?;
    Ok(created)
}

/// Every socket of every pool of `pools`.
pub(super) fn pooled(c: &mut Context<'_>, pools: RootId) -> Result<Vec<RootId>, RootedError> {
    let mut sockets = Vec::new();
    for key in c.enumerable_own_keys_rooted(pools, false, true)? {
        let list = c.get_property_rooted(pools, key)?;
        sockets.extend(c.array_like_values_rooted(list)?);
    }
    Ok(sockets)
}

pub(super) fn delete(c: &mut Context<'_>, pools: RootId, name: &str) -> Result<(), RootedError> {
    let key = c.string_rooted(name);
    c.delete_property_rooted(pools, key).map(drop)
}

/// `{ __proto__: null, ...options, ...this.options }`, with `path` from `socketPath` and the
/// server name a request implies.
fn connection_options(
    c: &mut Context<'_>,
    agent: RootId,
    request: RootId,
    options: RootId,
) -> Outcome {
    let merged = c.null_object_rooted()?;
    let own = get(c, agent, "options")?;
    for source in [options, own] {
        if !c.is_object_rooted(source)? {
            continue;
        }
        for key in c.enumerable_own_keys_rooted(source, true, true)? {
            let value = c.get_property_rooted(source, key)?;
            c.set_property_rooted(merged, key, value, merged)?;
        }
    }
    let socket_path = get(c, merged, "socketPath")?;
    if c.truthy_rooted(socket_path)? {
        put(c, merged, "path", socket_path)?;
    }
    let servername = get(c, merged, "servername")?;
    let empty = c
        .string_text(servername)?
        .is_some_and(|text| text.is_empty());
    if !c.truthy_rooted(servername)? && !empty {
        let name = server_name(c, merged, request)?;
        put(c, merged, "servername", name)?;
    }
    Ok(merged)
}

/// `calculateServerName(options, req)`.
fn server_name(c: &mut Context<'_>, options: RootId, request: RootId) -> Outcome {
    let host_name = c.string_rooted("host");
    let host_header = call_method(c, request, "getHeader", &[host_name])?;
    let name = if c.truthy_rooted(host_header)? {
        if !is_string(c, host_header) {
            return Err(
                match crate::modules::util_shared_vm::argument_type_error(
                    c,
                    host_header,
                    "options.headers.host",
                    "string",
                ) {
                    Ok(error) | Err(error) => error,
                },
            );
        }
        let header = c.to_string(host_header)?;
        let name = match header.strip_prefix('[') {
            Some(rest) => match rest.find(']') {
                Some(end) => rest[..end].to_owned(),
                None => header.clone(),
            },
            None => header.split(':').next().unwrap_or_default().to_owned(),
        };
        c.string_rooted(&name)
    } else {
        get(c, options, "host")?
    };
    let net = class(c, Class::Net)?;
    let is_ip = call_method(c, net, "isIP", &[name])?;
    if c.truthy_rooted(is_ip)? {
        return Ok(c.string_rooted(""));
    }
    Ok(name)
}

/// `addRequest(req, options, ...)`, or the legacy `(req, host, port, localAddress)` form,
/// which the options object it implies replaces.
pub(super) fn add_request(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<(), RootedError> {
    let [request, options] = first_args(c, args);
    let options = if is_string(c, options) {
        legacy_options(c, args)?
    } else {
        options
    };
    let options = connection_options(c, this, request, options)?;
    let name = agent_name(c, this, options)?;
    let sockets = get(c, this, "sockets")?;
    let in_use = pool(c, sockets, &name)?;
    let (socket, free_length) = take_free_socket(c, this, &name)?;
    let count = free_length + number(c, in_use, "length")?;
    if let Some(socket) = socket {
        call_method(c, this, "reuseSocket", &[socket, request])?;
        set_request_socket(c, this, request, socket)?;
        call_method(c, in_use, "push", &[socket])?;
    } else if count < number(c, this, "maxSockets")?
        && number(c, this, "totalSocketCount")? < number(c, this, "maxTotalSockets")?
    {
        let callback = function(c, Member::AssignCreated, "", &[this, request])?;
        call_method(c, this, "createSocket", &[request, options, callback])?;
    } else {
        let requests = get(c, this, "requests")?;
        let waiting = pool(c, requests, &name)?;
        put_slot(c, request, Slot::RequestOptions, options)?;
        call_method(c, waiting, "push", &[request])?;
    }
    Ok(())
}

/// The options object a legacy `addRequest(req, host, port, localAddress)` call implies.
fn legacy_options(c: &mut Context<'_>, args: &[RootId]) -> Result<RootId, RootedError> {
    let legacy = c.null_object_rooted()?;
    let [_, host, port, local] = first_args(c, args);
    put(c, legacy, "host", host)?;
    put(c, legacy, "port", port)?;
    put(c, legacy, "localAddress", local)?;
    Ok(legacy)
}

/// Takes the first reusable free socket of `name`, dropping destroyed ones first. Returns the
/// socket taken, if any, and the length of the free list it came from.
fn take_free_socket(
    c: &mut Context<'_>,
    this: RootId,
    name: &str,
) -> Result<(Option<RootId>, f64), RootedError> {
    let free_pools = get(c, this, "freeSockets")?;
    let free = get(c, free_pools, name)?;
    if !c.truthy_rooted(free)? {
        return Ok((None, 0.0));
    }
    drop_destroyed(c, free)?;
    let scheduling = get(c, this, "scheduling")?;
    let fifo = c.string_text(scheduling)?.as_deref() == Some(SCHEDULINGS[0]);
    let taken = call_method(c, free, if fifo { "shift" } else { "pop" }, &[])?;
    let socket = (!is_undefined(c, taken)).then_some(taken);
    if number(c, free, "length")? == 0.0 {
        delete(c, free_pools, name)?;
    }
    Ok((socket, number(c, free, "length")?))
}

/// Shifts the destroyed sockets off the front of a free list.
fn drop_destroyed(c: &mut Context<'_>, free: RootId) -> Result<(), RootedError> {
    loop {
        let first = get(c, free, "0")?;
        if number(c, free, "length")? > 0.0 && truthy_member(c, first, "destroyed")? {
            call_method(c, free, "shift", &[])?;
        } else {
            break;
        }
    }
    Ok(())
}

/// `createSocket(req, options, callback)`: `createConnection` with the agent's keep-alive.
pub(super) fn create_socket(
    c: &mut Context<'_>,
    this: RootId,
    request: RootId,
    options: RootId,
    callback: RootId,
) -> Result<(), RootedError> {
    let options = connection_options(c, this, request, options)?;
    let name = agent_name(c, this, options)?;
    let name_value = c.string_rooted(&name);
    put(c, options, "_agentKey", name_value)?;
    let null = c.null();
    put(c, options, "encoding", null)?;
    let called = c.array_rooted(&[])?;
    let created = function(
        c,
        Member::SocketCreated,
        "oncreate",
        &[this, name_value, options, callback, called],
    )?;
    if truthy_member(c, this, "keepAlive")? {
        let keep_alive = get(c, this, "keepAlive")?;
        put(c, options, "keepAlive", keep_alive)?;
        let delay = get(c, this, "keepAliveMsecs")?;
        put(c, options, "keepAliveInitialDelay", delay)?;
    }
    let socket = call_method(c, this, "createConnection", &[options, created])?;
    if c.truthy_rooted(socket)? {
        let null = c.null();
        let undefined = c.undefined();
        c.call_rooted(created, undefined, &[null, socket])?;
    }
    Ok(())
}

/// Removes `socket` from `pools[name]`, deleting the list once it empties.
fn remove_from(
    c: &mut Context<'_>,
    pools: RootId,
    name: &str,
    socket: RootId,
) -> Result<(), RootedError> {
    let list = get(c, pools, name)?;
    if !c.truthy_rooted(list)? {
        return Ok(());
    }
    let index = call_method(c, list, "indexOf", &[socket])?;
    let index = c.to_number(index)?;
    if index >= 0.0 {
        let start = c.number(index);
        let one = c.number(1.0);
        call_method(c, list, "splice", &[start, one])?;
        if number(c, list, "length")? == 0.0 {
            delete(c, pools, name)?;
        }
    }
    Ok(())
}

/// `removeSocket(socket, options)`: forgets the socket, then gives the next waiting request a
/// socket of its own.
pub(super) fn remove_socket(
    c: &mut Context<'_>,
    this: RootId,
    socket: RootId,
    options: RootId,
) -> Result<(), RootedError> {
    let name = agent_name(c, this, options)?;
    let sockets = get(c, this, "sockets")?;
    remove_from(c, sockets, &name, socket)?;
    if !truthy_member(c, socket, "writable")? {
        let free = get(c, this, "freeSockets")?;
        remove_from(c, free, &name, socket)?;
    }
    let requests = get(c, this, "requests")?;
    if let Some((request, options)) = next_request(c, sockets, requests, &name, options)? {
        if !is_nullish(c, options) {
            let undefined = c.undefined();
            put_slot(c, request, Slot::RequestOptions, undefined)?;
            let callback = function(c, Member::FreeCreated, "", &[request])?;
            call_method(c, this, "createSocket", &[request, options, callback])?;
        }
    }
    Ok(())
}

/// The request `removeSocket` serves next: the origin's first waiting request, with the removed
/// socket's options, else the first origin's request when that origin has no socket in use.
fn next_request(
    c: &mut Context<'_>,
    sockets: RootId,
    requests: RootId,
    name: &str,
    options: RootId,
) -> Result<Option<(RootId, RootId)>, RootedError> {
    let waiting = get(c, requests, name)?;
    if c.truthy_rooted(waiting)? && number(c, waiting, "length")? > 0.0 {
        return Ok(Some((get(c, waiting, "0")?, options)));
    }
    // Only the first origin with waiting requests is considered, as in Node.
    let origins = c.enumerable_own_keys_rooted(requests, false, true)?;
    let Some(&key) = origins.first() else {
        return Ok(None);
    };
    let origin = c.to_string(key)?;
    let in_use = get(c, sockets, &origin)?;
    let busy = c.truthy_rooted(in_use)? && number(c, in_use, "length")? > 0.0;
    if busy {
        return Ok(None);
    }
    let list = c.get_property_rooted(requests, key)?;
    let request = get(c, list, "0")?;
    let options = get_slot(c, request, Slot::RequestOptions)?;
    Ok(Some((request, options)))
}

/// `destroy()`: destroys every free and in-use socket of the agent.
pub(super) fn destroy_sockets(c: &mut Context<'_>, this: RootId) -> Outcome {
    for pool in ["freeSockets", "sockets"] {
        let pools = get(c, this, pool)?;
        for socket in pooled(c, pools)? {
            call_method(c, socket, "destroy", &[])?;
        }
    }
    Ok(c.undefined())
}
