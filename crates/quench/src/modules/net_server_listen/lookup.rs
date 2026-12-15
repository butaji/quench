//! DNS lookup of a named listen host, and the completion that binds the chosen address.
use super::bind::{queue_tcp_listen_error, record_connection_key};
use super::*;
use crate::modules::event_target_shared_vm::{install_members, Attrs, DataValue, Key, Member};
use std::net::{IpAddr, SocketAddr, ToSocketAddrs};

/// Starts Node's `dns.lookup(host, { all: true })`; its completion binds the server.
pub(super) fn start_host_lookup(
    context: &mut Context<'_>,
    server: RootId,
    host: RootId,
    port: u16,
    settings: &ListenSettings,
    generation: RootId,
) -> Result<(), RootedError> {
    let data = context.null_object_rooted()?;
    let port = context.number(f64::from(port));
    let reuse_port = context.boolean(settings.reuse_port);
    for (name, value) in [
        ("server", server),
        ("generation", generation),
        ("backlog", settings.backlog),
        ("port", port),
        ("reusePort", reuse_port),
    ] {
        let key = context.string_rooted(name);
        install_members(
            context,
            data,
            &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
            Attrs::ENUMERABLE,
            &[value],
        )?;
    }
    let callback = context.host_function_named_with_data(
        crate::host::shared_vm::operation!("netServerLookupCompleted"),
        "",
        data,
    )?;
    let dns = crate::host::shared_vm::commonjs::dns_module(context)?;
    let lookup = get(context, dns, "lookup")?;
    let options = context.object_rooted()?;
    let key = context.string_rooted("all");
    let yes = context.boolean(true);
    install_members(
        context,
        options,
        &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[yes],
    )?;
    context.call_rooted(lookup, dns, &[host, options, callback])?;
    publish_listen_event(context, "end", server, Some(settings.options), None)
}

/// The DNS completion of `start_host_lookup`: binds the first usable answer.
pub(crate) fn lookup_completed(
    context: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let data = context.host_function_data()?;
    let server = get(context, data, "server")?;
    if !lookup_is_current(context, data, server)? {
        return Ok(context.undefined());
    }
    let error = args.first().copied().unwrap_or_else(|| context.undefined());
    if context.truthy_rooted(error)? {
        return lookup_failed(context, server, error);
    }
    let addresses = args.get(1).copied().unwrap_or_else(|| context.undefined());
    let selected = select_dns_address(context, addresses)?;
    let (address, port) = resolved_endpoint(context, data, selected)?;
    listen_resolved(context, server, data, address, port)
}

/// A lookup answer for a superseded listen generation is ignored.
fn lookup_is_current(
    context: &mut Context<'_>,
    data: RootId,
    server: RootId,
) -> Result<bool, RootedError> {
    let generation = get(context, data, "generation")?;
    let current = get(context, server, "_listeningId")?;
    context.strict_equal_rooted(generation, current)
}

fn lookup_failed(
    context: &mut Context<'_>,
    server: RootId,
    error: RootId,
) -> Result<RootId, RootedError> {
    publish_listen_event(context, "error", server, None, Some(error))?;
    emit(context, server, "error", &[error])
}

/// The first answer that is not link-local IPv6, else the first answer, or undefined.
fn select_dns_address(context: &mut Context<'_>, addresses: RootId) -> Result<RootId, RootedError> {
    let iterator = context.iterator_rooted(addresses)?;
    let mut first = None;
    let selected = loop {
        let Some(address) = context.iterator_step_rooted(&iterator)? else {
            break first;
        };
        first.get_or_insert(address);
        let text = match get(context, address, "address") {
            Ok(text) => text,
            Err(error) => {
                let _ = context.iterator_close_rooted(&iterator);
                return Err(error);
            }
        };
        let link_local = context
            .string_text(text)?
            .and_then(|text| net_shared_vm::parse_ip(&text))
            .is_some_and(
                |address| matches!(address, IpAddr::V6(address) if address.is_unicast_link_local()),
            );
        if !link_local {
            context.iterator_close_rooted(&iterator)?;
            break Some(address);
        }
    };
    Ok(selected.unwrap_or_else(|| context.undefined()))
}

/// The socket address and requested port of a selected DNS answer; the address must be an IP.
fn resolved_endpoint(
    context: &mut Context<'_>,
    data: RootId,
    selected: RootId,
) -> Result<(SocketAddr, u16), RootedError> {
    let address = get(context, selected, "address")?;
    let address = context
        .string_text(address)?
        .ok_or_else(|| RootedError::host("DNS listen address is not a string"))?;
    let port = get(context, data, "port")?;
    let port = context
        .rooted_value(port)
        .and_then(|value| value.as_number())
        .unwrap_or(0.0) as u16;
    if net_shared_vm::parse_ip(&address).is_none() {
        return Err(RootedError::host("DNS listen address is not an IP literal"));
    }
    let socket = (address.as_str(), port)
        .to_socket_addrs()
        .map_err(|error| RootedError::host(error.to_string()))?
        .next()
        .ok_or_else(|| RootedError::host("DNS listen address is unavailable"))?;
    Ok((socket, port))
}

fn listen_resolved(
    context: &mut Context<'_>,
    server: RootId,
    data: RootId,
    address: SocketAddr,
    port: u16,
) -> Result<RootId, RootedError> {
    let reuse = get(context, data, "reusePort")?;
    let reuse = context.truthy_rooted(reuse)?;
    let backlog = get(context, data, "backlog")?;
    let backlog = net_shared_vm::convert_listen_backlog(context, backlog)?;
    let shared = node_state(context);
    let listener = net_shared_vm::listen_with_reuse_port(
        &mut shared.borrow_mut().tcp,
        address,
        reuse,
        backlog,
    );
    let listener = match listener {
        Ok(listener) => listener,
        Err(error) => {
            let address = address.ip().to_string();
            return queue_tcp_listen_error(context, server, error, &address, port);
        }
    };
    let result = net_shared_vm::register_server(context, server, listener)?;
    record_connection_key(context, server, listener, port)?;
    publish_listen_event(context, "asyncEnd", server, None, None)?;
    Ok(result)
}
