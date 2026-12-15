//! Wildcard TCP binds for net.Server listen, the connection key they record, and listen errors.
use super::*;
use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use crate::modules::node_errors_shared_vm::{ErrorClass, plain_text_coded};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

/// Node's `family` numbers in a `_connectionKey`.
const IPV4_KEY_FAMILY: u8 = 4;
const IPV6_KEY_FAMILY: u8 = 6;

/// Binds the unspecified host on `settings.options`' backlog, then completes the listen.
pub(super) fn listen_wildcard_endpoint(
    context: &mut Context<'_>,
    server: RootId,
    settings: &ListenSettings,
    port: u16,
) -> Result<RootId, RootedError> {
    let backlog = net_shared_vm::convert_listen_backlog(context, settings.backlog)?;
    let listener = match listen_wildcard(context, port, settings.reuse_port, backlog) {
        Ok(listener) => listener,
        // The reported address is the IPv6 wildcard even when the IPv4 fallback failed.
        Err(error) => return queue_tcp_listen_error(context, server, error, "::", port),
    };
    let result = net_shared_vm::register_server(context, server, listener)?;
    publish_listen_events(
        context,
        &["asyncEnd", "end"],
        server,
        Some(settings.options),
    )?;
    record_connection_key(context, server, listener, port)?;
    Ok(result)
}

/// Node's unspecified-host listen: the IPv6 wildcard, then the IPv4 wildcard if that fails.
fn listen_wildcard(
    context: &mut Context<'_>,
    port: u16,
    reuse_port: bool,
    backlog: i32,
) -> Result<u64, std::io::Error> {
    let v6 = SocketAddr::new(IpAddr::V6(Ipv6Addr::UNSPECIFIED), port);
    let v4 = SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), port);
    let shared = node_state(context);
    let first = net_shared_vm::listen_with_reuse_port(
        &mut shared.borrow_mut().tcp,
        v6,
        reuse_port,
        backlog,
    );
    match first {
        Err(_) => net_shared_vm::listen_with_reuse_port(
            &mut shared.borrow_mut().tcp,
            v4,
            reuse_port,
            backlog,
        ),
        result => result,
    }
}

/// Records Node's `_connectionKey` (family, bound address, requested port) after a listen.
pub(super) fn record_connection_key(
    context: &mut Context<'_>,
    server: RootId,
    listener: u64,
    port: u16,
) -> Result<(), RootedError> {
    let Some(bound) = net_shared_vm::address(&node_state(context).borrow().tcp, listener) else {
        return Ok(());
    };
    let family = if bound.ip().is_ipv6() {
        IPV6_KEY_FAMILY
    } else {
        IPV4_KEY_FAMILY
    };
    let key = context.string_rooted("_connectionKey");
    let value = context.string_rooted(&format!("{family}:{}:{port}", bound.ip()));
    if !context.set_property_rooted(server, key, value, server)? {
        return Err(RootedError::host("cannot set net server connection key"));
    }
    Ok(())
}

/// Queues the `error` and `end` events and the `listenError` tick for a failed TCP listen.
pub(super) fn queue_tcp_listen_error(
    context: &mut Context<'_>,
    server: RootId,
    error: std::io::Error,
    address: &str,
    port: u16,
) -> Result<RootId, RootedError> {
    let error = listen_error_object(context, &error, address, port)?;
    publish_listen_event(context, "error", server, None, Some(error))?;
    publish_listen_event(context, "end", server, None, None)?;
    let callback = context.host_function(crate::host::shared_vm::operation!("netListenError"))?;
    let receiver = context.undefined();
    crate::modules::shared_event_loop::queue_next_tick(
        context,
        callback,
        receiver,
        &[server, error],
    )?;
    Ok(server)
}

fn listen_error_object(
    context: &mut Context<'_>,
    error: &std::io::Error,
    address: &str,
    port: u16,
) -> Result<RootId, RootedError> {
    let errno = error.raw_os_error().map(|value| -f64::from(value));
    let code = errno
        .map(crate::modules::util_system_error_shared_vm::system_error_name)
        .unwrap_or_else(|| "UNKNOWN".to_owned());
    let reason = error.to_string();
    let reason = reason
        .split(" (os error")
        .next()
        .unwrap_or(&reason)
        .to_lowercase();
    let object = plain_text_coded(
        context,
        ErrorClass::Error,
        &code,
        &format!("listen {code}: {reason} {address}:{port}"),
    )?;
    define_error_fields(context, object, errno, address, port)?;
    Ok(object)
}

fn define_error_fields(
    context: &mut Context<'_>,
    object: RootId,
    errno: Option<f64>,
    address: &str,
    port: u16,
) -> Result<(), RootedError> {
    for (name, text) in [("syscall", "listen"), ("address", address)] {
        let key = context.string_rooted(name);
        let value = context.string_rooted(text);
        install_members(
            context,
            object,
            &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
            Attrs::ENUMERABLE,
            &[value],
        )?;
    }
    if let Some(errno) = errno {
        let key = context.string_rooted("errno");
        let value = context.number(errno);
        install_members(
            context,
            object,
            &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
            Attrs::ENUMERABLE,
            &[value],
        )?;
    }
    let key = context.string_rooted("port");
    let port = context.number(f64::from(port));
    install_members(
        context,
        object,
        &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[port],
    )?;
    Ok(())
}
