//! The worker's shared servers: listening through the primary, on the handle it sends or on
//! the connections it hands off round-robin.
use super::super::{
    Pending, assign, function, next_tick, number_option, process, send, text, with_state,
};
use crate::modules::js::{Context, call_method, get, set};
use crate::modules::node_errors_shared_vm::{ErrorClass, plain_text_coded};
use crate::modules::private_slots;
use quench_runtime::{RootId, RootedError};

/// Node's address-type code of an IPv4 listener, as `queryServer` reports it.
const IPV4_ADDRESS_TYPE: f64 = 4.0;
/// Node's address-type code of an IPv6 listener, as `queryServer` reports it.
const IPV6_ADDRESS_TYPE: f64 = 6.0;
/// The primary's key for a server this worker listens on through it.
const SERVER_KEY: &str = "\0quench:cluster:key";
/// A round-robin server's address, as the primary's server reported it.
const SERVER_ADDRESS: &str = "\0quench:cluster:address";
const FAKE_HANDLE_METHODS: [&str; 4] = ["close", "listen", "ref", "unref"];
/// The fields of a worker's `queryServer` (and later `listening`) message.
const QUERY_FIELDS: [&str; 7] = [
    "act",
    "index",
    "data",
    "address",
    "port",
    "addressType",
    "backlog",
];
/// `cluster._getServer` for `server.listen(port[, host])` in a worker.
pub(crate) fn listen(
    c: &mut Context<'_>,
    server: RootId,
    host: Option<String>,
    port: f64,
    backlog: RootId,
) -> Result<RootId, RootedError> {
    let address_type = if host.as_deref().is_some_and(|host| host.contains(':')) {
        IPV6_ADDRESS_TYPE
    } else {
        IPV4_ADDRESS_TYPE
    };
    let address = host.clone().unwrap_or_default();
    let index = next_server_index(c, &address, port, address_type);
    let message = query_message(c, host.as_deref(), port, address_type, index, backlog)?;
    let pending = Pending::QueryServer {
        server: c.retain(server)?,
        message: c.retain(message)?,
    };
    send_query(c, message, Some(pending))?;
    let announce = function(
        c,
        crate::host::shared_vm::operation!("clusterChildServerListening"),
        "",
        message,
    )?;
    let event = c.string_rooted("listening");
    call_method(c, server, "once", &[event, announce])?;
    Ok(server)
}

/// The index of the next `queryServer` for `address:port:type`, recorded as used on this worker.
fn next_server_index(c: &mut Context<'_>, address: &str, port: f64, address_type: f64) -> usize {
    let indexes_key = format!("{address}:{port}:{address_type}:");
    with_state(c, |state| {
        let (next, used) = state.indexes.entry(indexes_key).or_default();
        let index = *next;
        *next += 1;
        used.push(index);
        index
    })
}

/// The `queryServer` message that asks the primary for a handle or a server key.
fn query_message(
    c: &mut Context<'_>,
    host: Option<&str>,
    port: f64,
    address_type: f64,
    index: usize,
    backlog: RootId,
) -> Result<RootId, RootedError> {
    let message = c.object_rooted()?;
    let address = match host {
        Some(host) => c.string_rooted(host),
        None => c.null(),
    };
    let null = c.null();
    let port = c.number(port);
    let address_type = c.number(address_type);
    let index = c.number(index as f64);
    let act = c.string_rooted("queryServer");
    for (name, value) in [
        ("act", act),
        ("index", index),
        ("data", null),
        ("address", address),
        ("port", port),
        ("addressType", address_type),
        ("backlog", backlog),
    ] {
        set(c, message, name, value)?;
    }
    Ok(message)
}
/// Once a worker's server listens, the primary hears where (`act: 'listening'`).
pub(crate) fn server_listening(
    c: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let message = c.host_function_data()?;
    let address = call_method(c, this, "address", &[])?;
    let port = if c.is_object_rooted(address)? {
        get(c, address, "port")?
    } else {
        c.undefined()
    };
    if c.truthy_rooted(port)? {
        set(c, message, "port", port)?;
    }
    let act = c.string_rooted("listening");
    set(c, message, "act", act)?;
    send_query(c, message, None)?;
    Ok(c.undefined())
}
fn send_query(
    c: &mut Context<'_>,
    message: RootId,
    pending: Option<Pending>,
) -> Result<(), RootedError> {
    let fields = QUERY_FIELDS
        .into_iter()
        .map(|name| get(c, message, name).map(|value| (name, value)))
        .collect::<Result<Vec<_>, _>>()?;
    let process = process(c)?;
    send(c, process, &fields, None, pending)?;
    Ok(())
}
/// The primary answered `queryServer`: listen on its handle, or wait for its connections.
pub(super) fn listen_on_reply(
    c: &mut Context<'_>,
    server: RootId,
    query: RootId,
    reply: RootId,
    handle: Option<RootId>,
) -> Result<(), RootedError> {
    let errno = get(c, reply, "errno")?;
    if let Some(errno) = number_option(c, errno).filter(|errno| *errno != 0.0) {
        return listen_error(c, server, query, errno);
    }
    let key = get(c, reply, "key")?;
    private_slots::write(c, server, SERVER_KEY, key)?;
    let key = c.to_string(key)?;
    let retained = c.retain(server)?;
    with_state(c, |state| state.worker_servers.insert(key, retained));
    if let Some(handle) = handle {
        crate::modules::net_server_listen::listen(c, server, &[handle])?;
        return Ok(());
    }
    let sockname = get(c, reply, "sockname")?;
    private_slots::write(c, server, SERVER_ADDRESS, sockname)?;
    let fake = fake_server_handle(c, server)?;
    set(c, server, "_handle", fake)?;
    let emit = get(c, server, "emit")?;
    let event = c.string_rooted("listening");
    next_tick(c, emit, server, &[event])?;
    Ok(())
}

/// The stand-in handle a round-robin server holds: every method is a no-op, and it names its server.
fn fake_server_handle(c: &mut Context<'_>, server: RootId) -> Result<RootId, RootedError> {
    let fake = c.object_rooted()?;
    let undefined = c.undefined();
    for name in FAKE_HANDLE_METHODS {
        let method = function(
            c,
            crate::host::shared_vm::operation!("clusterFakeHandleNoop"),
            name,
            undefined,
        )?;
        set(c, fake, name, method)?;
    }
    let owner = crate::modules::net_reference_shared_vm::owner_symbol(c)?;
    c.set_property_rooted(fake, owner, server, fake)?;
    Ok(fake)
}
pub(crate) fn fake_handle_noop(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    Ok(c.number(0.0))
}
/// Node's `ExceptionWithHostPort(errno, 'bind', address, port)` on the server.
fn listen_error(
    c: &mut Context<'_>,
    server: RootId,
    query: RootId,
    errno: f64,
) -> Result<(), RootedError> {
    let code = crate::modules::util_system_error_shared_vm::system_error_name(errno);
    let address = get(c, query, "address")?;
    let address_text = c.to_string(address)?;
    let port = get(c, query, "port")?;
    let port_text = c.to_string(port)?;
    let error = plain_text_coded(
        c,
        ErrorClass::Error,
        &code,
        &format!("bind {code} {address_text}:{port_text}"),
    )?;
    let errno = c.number(errno);
    set(c, error, "errno", errno)?;
    let syscall = c.string_rooted("bind");
    set(c, error, "syscall", syscall)?;
    set(c, error, "address", address)?;
    set(c, error, "port", port)?;
    let event = c.string_rooted("error");
    call_method(c, server, "emit", &[event, error])?;
    Ok(())
}
/// A round-robin connection: accept it unless the server is full, and acknowledge.
pub(super) fn connection(
    c: &mut Context<'_>,
    message: RootId,
    handle: Option<RootId>,
) -> Result<(), RootedError> {
    let key = text(c, message, "key")?.unwrap_or_default();
    let server = with_state(c, |state| state.worker_servers.get(&key).copied());
    let accepted = match server {
        Some(server) => server_has_room(c, server)?,
        None => false,
    };
    let sequence = get(c, message, "seq")?;
    let accepted_value = c.boolean(accepted);
    let process = process(c)?;
    send(
        c,
        process,
        &[("ack", sequence), ("accepted", accepted_value)],
        None,
        None,
    )?;
    let Some(handle) = handle else {
        return Ok(());
    };
    hand_off(c, server.filter(|_| accepted), handle)
}

/// Passes an accepted connection's handle to its server, or closes the handle when refused.
fn hand_off(
    c: &mut Context<'_>,
    server: Option<RootId>,
    handle: RootId,
) -> Result<(), RootedError> {
    match server {
        Some(server) => {
            let receiver = get(c, server, "_handle")?;
            let status = c.number(0.0);
            let undefined = c.undefined();
            crate::modules::net_server_admission::on_connection(
                c,
                undefined,
                &[receiver, status, handle],
            )?;
        }
        None => {
            call_method(c, handle, "close", &[])?;
        }
    }
    Ok(())
}

/// Whether a round-robin server takes one more connection under its `maxConnections` bound.
fn server_has_room(c: &mut Context<'_>, server: RootId) -> Result<bool, RootedError> {
    let maximum = get(c, server, "maxConnections")?;
    let Some(maximum) = number_option(c, maximum) else {
        return Ok(true);
    };
    let connections = get(c, server, "_connections")?;
    let drop = get(c, server, "dropMaxConnection")?;
    let full = number_option(c, connections).unwrap_or_default() >= maximum;
    Ok(!(full && !c.truthy_rooted(drop)?))
}
/// `server.address()` of a round-robin server: the primary's listening address.
pub(crate) fn server_address(
    c: &mut Context<'_>,
    server: RootId,
) -> Result<Option<RootId>, RootedError> {
    let Some(address) = private_slots::read(c, server, SERVER_ADDRESS)? else {
        return Ok(None);
    };
    if !c.is_object_rooted(address)? {
        return Ok(None);
    }
    let copy = c.object_rooted()?;
    assign(c, copy, address)?;
    Ok(Some(copy))
}
/// `server.close()` of a server shared through the primary: the primary forgets this worker.
pub(crate) fn server_closed(c: &mut Context<'_>, server: RootId) -> Result<(), RootedError> {
    let Some(key) = private_slots::read(c, server, SERVER_KEY)? else {
        return Ok(());
    };
    let Some(key_text) = c.string_text(key)? else {
        return Ok(());
    };
    let undefined = c.undefined();
    private_slots::write(c, server, SERVER_KEY, undefined)?;
    private_slots::write(c, server, SERVER_ADDRESS, undefined)?;
    if let Some(retained) = with_state(c, |state| state.worker_servers.remove(&key_text)) {
        c.release_root(retained);
    }
    let process = process(c)?;
    let act = c.string_rooted("close");
    send(c, process, &[("act", act), ("key", key)], None, None)?;
    Ok(())
}
