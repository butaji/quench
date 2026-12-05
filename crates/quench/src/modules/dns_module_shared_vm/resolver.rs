//! The Resolver base: channel construction, the server list and local address, and the
//! methods every Resolver shares.

use super::delivery::{ip_family, number};
use super::intrinsics::intrinsics;
use super::tables::{CHANNEL_OPTIONS, IANA_DNS_PORT, IPV6};
use crate::modules::js::{Context, Outcome, arg, call_method, get, is_undefined, put};
use quench_runtime::{RootId, RootedError};

/// The resolver channel options `new Resolver(options)` accepts.
fn channel(c: &mut Context<'_>, options: RootId) -> Outcome {
    let mut settings = CHANNEL_OPTIONS.map(|option| option.default);
    if c.is_object_rooted(options)? {
        for (setting, option) in settings.iter_mut().zip(CHANNEL_OPTIONS) {
            let value = get(c, options, option.name)?;
            if !is_undefined(c, value) {
                let maximum = c.number(option.maximum);
                *setting = crate::modules::util_shared_vm::validate_integer(
                    c,
                    value,
                    &format!("options.{}", option.name),
                    option.minimum,
                    maximum,
                )?;
            }
        }
    } else if !is_undefined(c, options) {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            c, options, "options", "Object",
        )?);
    }
    let binding = crate::host::shared_vm::commonjs::cares_binding(c)?;
    let channel = get(c, binding, "ChannelWrap")?;
    let arguments = settings.map(|setting| c.number(setting));
    c.construct_rooted(channel, channel, &arguments)
}

pub(crate) fn resolver_base(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let options = arg(c, args, 0);
    let handle = channel(c, options)?;
    put(c, this, "_handle", handle)?;
    Ok(this)
}

pub(crate) fn resolver_construct(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    if c.new_target_rooted().is_none() {
        let error =
            c.type_error_rooted("Class constructor Resolver cannot be invoked without 'new'")?;
        return Err(c.throw(error));
    }
    resolver_base(c, this, args)
}

/// The channel handle a Resolver keeps as `_handle`.
pub(super) fn handle(c: &mut Context<'_>, this: RootId) -> Outcome {
    get(c, this, "_handle")
}

pub(crate) fn resolver_cancel(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let handle = handle(c, this)?;
    call_method(c, handle, "cancel", &[])?;
    Ok(c.undefined())
}

pub(crate) fn resolver_get_servers(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let handle = handle(c, this)?;
    let servers = call_method(c, handle, "getServers", &[])?;
    let pairs = if c.is_object_rooted(servers)? {
        c.array_like_values_rooted(servers)?
    } else {
        Vec::new()
    };
    let mut listed = Vec::with_capacity(pairs.len());
    for pair in pairs {
        let address = get(c, pair, "0")?;
        let address = c.to_string(address)?;
        let port = get(c, pair, "1")?;
        let port = number(c, port).unwrap_or(0.0);
        let text = if port == 0.0 || port == IANA_DNS_PORT {
            address
        } else if ip_family(&address) == IPV6 {
            format!("[{address}]:{port}")
        } else {
            format!("{address}:{port}")
        };
        listed.push(c.string_rooted(&text));
    }
    c.array_rooted(&listed)
}

/// One `setServers` entry as `[family, address, port]`: an address, `[v6]:port` or `v4:port`.
fn server_entry(text: &str) -> Option<(f64, String, f64)> {
    let family = ip_family(text);
    if family != 0.0 {
        return Some((family, text.to_owned(), IANA_DNS_PORT));
    }
    bracketed_server(text).or_else(|| host_port_server(text))
}

/// `[v6]` or `[v6]:port`; the port defaults to `IANA_DNS_PORT`.
fn bracketed_server(text: &str) -> Option<(f64, String, f64)> {
    let (host, tail) = text.strip_prefix('[')?.split_once(']')?;
    let family = ip_family(host);
    (!host.contains(['[', ']']) && family != 0.0).then(|| {
        (
            family,
            host.to_owned(),
            bracket_tail_port(tail).unwrap_or(IANA_DNS_PORT),
        )
    })
}

/// The `:port` after a bracketed address: empty means the default port.
fn bracket_tail_port(tail: &str) -> Option<f64> {
    if tail.is_empty() {
        return Some(IANA_DNS_PORT);
    }
    let digits = tail.strip_prefix(':')?;
    (!digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())).then(|| {
        digits
            .parse::<f64>()
            .ok()
            .filter(|port| *port != 0.0)
            .unwrap_or(IANA_DNS_PORT)
    })
}

/// `host:port` or a bare address.
fn host_port_server(text: &str) -> Option<(f64, String, f64)> {
    let (host, port) = match text.rsplit_once(':') {
        Some((host, port))
            if !host.is_empty()
                && !port.is_empty()
                && port.bytes().all(|byte| byte.is_ascii_digit()) =>
        {
            (host, port.parse::<f64>().ok()?)
        }
        _ => (text, IANA_DNS_PORT),
    };
    let family = ip_family(host);
    (family != 0.0).then(|| (family, host.to_owned(), port))
}

pub(crate) fn resolver_set_servers(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let servers = arg(c, args, 0);
    if !c.is_array_rooted(servers)? {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            c, servers, "servers", "Array",
        )?);
    }
    let handle = handle(c, this)?;
    let original = call_method(c, handle, "getServers", &[])?;
    let list = server_list(c, servers)?;
    let status = call_method(c, handle, "setServers", &[list])?;
    if number(c, status).is_some_and(|status| status != 0.0) {
        call_method(c, handle, "setServers", &[original])?;
        return reject_servers(c, servers, status);
    }
    Ok(c.undefined())
}

/// The `[family, address, port]` list `setServers` receives, parsed from `servers`.
fn server_list(c: &mut Context<'_>, servers: RootId) -> Result<RootId, RootedError> {
    let entries = c.array_like_values_rooted(servers)?;
    let mut parsed = Vec::with_capacity(entries.len());
    for (index, entry) in entries.into_iter().enumerate() {
        let text = crate::modules::util_shared_vm::validate_string(
            c,
            entry,
            &format!("servers[{index}]"),
        )?;
        let Some((family, address, port)) = server_entry(&text) else {
            return Err(
                crate::modules::node_errors_shared_vm::throw_coded_type_error(
                    c,
                    crate::modules::codes::INVALID_IP_ADDRESS,
                    &format!("Invalid IP address: {text}"),
                ),
            );
        };
        let family = c.number(family);
        let address = c.string_rooted(&address);
        let port = c.number(port);
        parsed.push(c.array_rooted(&[family, address, port])?);
    }
    c.array_rooted(&parsed)
}

/// c-ares refused the list: report its reason and the servers it was given.
fn reject_servers(c: &mut Context<'_>, servers: RootId, status: RootId) -> Outcome {
    let binding = intrinsics(c)?.binding;
    let reason = call_method(c, binding, "strerror", &[status])?;
    let reason = c.to_string(reason)?;
    let servers = c.to_string(servers)?;
    let error = c.error_rooted(&format!(
        "c-ares failed to set servers: \"{reason}\" [{servers}]"
    ))?;
    crate::modules::node_errors_shared_vm::decorate_error(
        c,
        error,
        crate::modules::codes::DNS_SET_SERVERS_FAILED,
    )?;
    Err(c.throw(error))
}

pub(crate) fn resolver_set_local_address(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Outcome {
    let (ipv4, ipv6) = (arg(c, args, 0), arg(c, args, 1));
    crate::modules::util_shared_vm::validate_string(c, ipv4, "ipv4")?;
    if !is_undefined(c, ipv6) {
        crate::modules::util_shared_vm::validate_string(c, ipv6, "ipv6")?;
    }
    let handle = handle(c, this)?;
    call_method(c, handle, "setLocalAddress", &[ipv4, ipv6])?;
    Ok(c.undefined())
}
