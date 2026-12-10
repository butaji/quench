//! Net lookup callbacks retain endpoint ownership before requesting OS connect.
use super::net_shared_vm;
use crate::modules::js::{define, get, node_state};
use quench_runtime::{NativeContext, RootId, RootedError};

const IPV4_FAMILY: f64 = super::net_config::IPV4_FAMILY as f64;
const IPV6_FAMILY: f64 = super::net_config::IPV6_FAMILY as f64;

fn is_ip_family(family: Option<f64>) -> bool {
    family.is_some_and(|value| value == IPV4_FAMILY || value == IPV6_FAMILY)
}

/// The value of a lookup option, or `fallback` when the options object is absent.
fn option_value(
    context: &mut NativeContext<'_>,
    options: RootId,
    has_options: bool,
    name: &str,
    fallback: RootId,
) -> Result<RootId, RootedError> {
    if has_options {
        get(context, options, name)
    } else {
        Ok(fallback)
    }
}

/// The `dns.lookup` hints: the option when truthy, else zero; `AI_ADDRCONFIG` for an
/// unspecified family.
fn dns_hints(
    context: &mut NativeContext<'_>,
    options: RootId,
    has_options: bool,
    family_number: Option<f64>,
    undefined: RootId,
) -> Result<RootId, RootedError> {
    let hints = option_value(context, options, has_options, "hints", undefined)?;
    let mut hints = if context.truthy_rooted(hints)? {
        hints
    } else {
        context.number(0.0)
    };
    if !is_ip_family(family_number)
        && context
            .rooted_value(hints)
            .and_then(|value| value.as_number())
            == Some(0.0)
    {
        #[cfg(unix)]
        {
            hints = context.number(f64::from(libc::AI_ADDRCONFIG));
        }
    }
    Ok(hints)
}

/// The `lookup` option, or the default `dns.lookup`.
fn lookup_function(
    context: &mut NativeContext<'_>,
    options: RootId,
    has_options: bool,
    undefined: RootId,
) -> Result<RootId, RootedError> {
    let lookup = option_value(context, options, has_options, "lookup", undefined)?;
    if context.truthy_rooted(lookup)? {
        return Ok(lookup);
    }
    let dns = crate::host::shared_vm::commonjs::dns_module(context)?;
    get(context, dns, "lookup")
}

/// The state object a lookup callback reads back from its host function data.
fn lookup_owner(
    context: &mut NativeContext<'_>,
    socket: RootId,
    host: RootId,
    port: RootId,
    options: RootId,
    id: u64,
    all: bool,
) -> Result<RootId, RootedError> {
    let owner = context.object_rooted()?;
    let id_root = context.number(id as f64);
    let all_root = context.boolean(all);
    for (name, value) in [
        ("id", id_root),
        ("socket", socket),
        ("host", host),
        ("port", port),
        ("options", options),
        ("all", all_root),
    ] {
        define(context, owner, name, value)?;
    }
    Ok(owner)
}

pub(super) fn start(
    context: &mut NativeContext<'_>,
    socket: RootId,
    host: RootId,
    port: RootId,
    options: RootId,
) -> Result<RootId, RootedError> {
    let state = node_state(context);
    let id =
        net_shared_vm::reserve_lookup(&mut state.borrow_mut().tcp).map_err(RootedError::host)?;
    net_shared_vm::register_socket(context, socket, id)?;
    let undefined = context.undefined();
    let has_options = context.is_object_rooted(options)?;
    let family = option_value(context, options, has_options, "family", undefined)?;
    let family = match context.string_text(family)?.as_deref() {
        Some("IPv4") => context.number(IPV4_FAMILY),
        Some("IPv6") => context.number(IPV6_FAMILY),
        _ => family,
    };
    let family_number = family_of(context, family);
    let local_address = option_value(context, options, has_options, "localAddress", undefined)?;
    let auto = super::net_options_shared_vm::connect_family_options(context, options)?;
    let all = !is_ip_family(family_number) && !context.truthy_rooted(local_address)? && auto;
    let dns_options = context.object_rooted()?;
    define(context, dns_options, "family", family)?;
    let hints = dns_hints(context, options, has_options, family_number, undefined)?;
    define(context, dns_options, "hints", hints)?;
    if all {
        let yes = context.boolean(true);
        define(context, dns_options, "all", yes)?;
    }
    let lookup = lookup_function(context, options, has_options, undefined)?;
    let owner = lookup_owner(context, socket, host, port, options, id, all)?;
    let callback = context.host_function_named_with_data(
        crate::host::shared_vm::operation!("netLookupResult"),
        "emitLookup",
        owner,
    )?;
    let name = context.string_rooted("_host");
    context.set_property_rooted(socket, name, host, socket)?;
    context.call_rooted(lookup, undefined, &[host, dns_options, callback])?;
    Ok(socket)
}

/// The numeric family of a lookup callback value, when it is a number.
fn family_of(context: &NativeContext<'_>, family: RootId) -> Option<f64> {
    context
        .rooted_value(family)
        .and_then(|value| value.as_number())
}

fn active(context: &mut NativeContext<'_>, socket: RootId, id: u64) -> Result<bool, RootedError> {
    let state = node_state(context);
    if !net_shared_vm::is_looking_up(&state.borrow().tcp, id) {
        return Ok(false);
    }
    let connecting = get(context, socket, "connecting")?;
    context.truthy_rooted(connecting)
}
fn emit_lookup(
    context: &mut NativeContext<'_>,
    socket: RootId,
    error: RootId,
    ip: RootId,
    family: RootId,
    host: RootId,
) -> Result<(), RootedError> {
    let emit = get(context, socket, "emit")?;
    let event = context.string_rooted("lookup");
    context.call_rooted(emit, socket, &[event, error, ip, family, host])?;
    Ok(())
}
fn fail(
    context: &mut NativeContext<'_>,
    socket: RootId,
    error: RootId,
) -> Result<RootId, RootedError> {
    let callback = context.host_function(crate::host::shared_vm::operation!("netLookupError"))?;
    let undefined = context.undefined();
    super::shared_event_loop::queue_next_tick(context, callback, undefined, &[socket, error])?;
    Ok(undefined)
}
fn detail(context: &mut NativeContext<'_>, value: RootId) -> Result<String, RootedError> {
    if context.is_symbol_rooted(value)? {
        let inspect = super::util_shared_vm::internal_inspect(context)?;
        let undefined = context.undefined();
        let text = context.call_rooted(inspect, undefined, &[value])?;
        context.to_string(text)
    } else {
        context.to_string(value)
    }
}
fn invalid_ip(context: &mut NativeContext<'_>, ip: RootId) -> Result<RootId, RootedError> {
    let ip = if context.is_object_rooted(ip)? && !context.is_callable_rooted(ip)? {
        let inspect = super::util_shared_vm::internal_inspect(context)?;
        let options = context.object_rooted()?;
        let depth = context.number(0.0);
        define(context, options, "depth", depth)?;
        let undefined = context.undefined();
        let text = context.call_rooted(inspect, undefined, &[ip, options])?;
        context.to_string(text)?
    } else {
        detail(context, ip)?
    };
    let error = context.type_error_rooted(&format!("Invalid IP address: {ip}"))?;
    super::node_errors_shared_vm::decorate_type_error(
        context,
        error,
        crate::modules::codes::INVALID_IP_ADDRESS,
    )?;
    Ok(error)
}
fn invalid_family(
    context: &mut NativeContext<'_>,
    owner: RootId,
    family: RootId,
) -> Result<RootId, RootedError> {
    let options = get(context, owner, "options")?;
    let (host, port) = if context.is_object_rooted(options)? {
        (
            get(context, options, "host")?,
            get(context, options, "port")?,
        )
    } else {
        (get(context, owner, "host")?, get(context, owner, "port")?)
    };
    let family_text = detail(context, family)?;
    let host_text = detail(context, host)?;
    let port_text = detail(context, port)?;
    let error = context.range_error_rooted(&format!(
        "Invalid address family: {family_text} {host_text}:{port_text}"
    ))?;
    super::node_errors_shared_vm::decorate_range_error(
        context,
        error,
        crate::modules::codes::INVALID_ADDRESS_FAMILY,
    )?;
    define(context, error, "host", host)?;
    define(context, error, "port", port)?;
    Ok(error)
}

/// The arguments of one lookup callback, with the owner state it reports into.
struct Delivery {
    socket: RootId,
    host: RootId,
    owner: RootId,
    id: u64,
    all: bool,
    error: RootId,
    ip: RootId,
    family: RootId,
    undefined: RootId,
}

/// The usable destinations of a lookup, and the first address the callback gave.
struct Collected {
    destinations: Vec<(String, f64)>,
    first: Option<(RootId, RootId)>,
}

/// Ends the callback early when the socket stopped looking up or the lookup failed:
/// `Some(value)` is the callback's return value.
fn initial_gate(
    context: &mut NativeContext<'_>,
    d: &Delivery,
) -> Result<Option<RootId>, RootedError> {
    if d.all {
        if !active(context, d.socket, d.id)? {
            return Ok(Some(d.undefined));
        }
        if context.truthy_rooted(d.error)? {
            emit_lookup(context, d.socket, d.error, d.undefined, d.undefined, d.host)?;
            return fail(context, d.socket, d.error).map(Some);
        }
        return Ok(None);
    }
    emit_lookup(context, d.socket, d.error, d.ip, d.family, d.host)?;
    if !active(context, d.socket, d.id)? {
        return Ok(Some(d.undefined));
    }
    if context.truthy_rooted(d.error)? {
        return fail(context, d.socket, d.error).map(Some);
    }
    Ok(None)
}

/// Gathers each address of an `all` result, emitting every entry; `None` when the
/// socket stops looking up part way through.
fn collect_all(
    context: &mut NativeContext<'_>,
    d: &Delivery,
) -> Result<Option<Collected>, RootedError> {
    let length = get(context, d.ip, "length")?;
    let zero = context.number(0.0);
    let length = context.subtract_rooted(length, zero)?;
    let length = context
        .rooted_value(length)
        .and_then(|value| value.as_number())
        .unwrap_or(0.0)
        .max(0.0) as usize;
    let mut destinations = Vec::new();
    let mut first = None;
    for index in 0..length {
        let address = get(context, d.ip, &index.to_string())?;
        let value = get(context, address, "address")?;
        let family = get(context, address, "family")?;
        first.get_or_insert((value, family));
        emit_lookup(context, d.socket, d.error, value, family, d.host)?;
        if !active(context, d.socket, d.id)? {
            return Ok(None);
        }
        if let Some(text) = context
            .string_text(value)?
            .filter(|text| net_shared_vm::parse_ip(text).is_some())
        {
            let family_number = family_of(context, family);
            if is_ip_family(family_number) && !destinations.iter().any(|(old, _)| old == &text) {
                destinations.push((text, family_number.expect("validated family")));
            }
        }
    }
    Ok(Some(Collected {
        destinations,
        first,
    }))
}

/// The single address of a non-`all` result, when it is a usable IP of a known family.
fn collect_single(context: &mut NativeContext<'_>, d: &Delivery) -> Result<Collected, RootedError> {
    let mut destinations = Vec::new();
    if let Some(text) = context
        .string_text(d.ip)?
        .filter(|text| net_shared_vm::parse_ip(text).is_some())
    {
        let family_number = family_of(context, d.family);
        if is_ip_family(family_number) {
            destinations.push((text, family_number.expect("validated family")));
        }
    }
    Ok(Collected {
        destinations,
        first: Some((d.ip, d.family)),
    })
}

/// Interleaves the address families, starting with the family of the first valid result.
fn interleave_by_family(destinations: &[(String, f64)]) -> Vec<String> {
    let preferred = destinations[0].1;
    let mut preferred_group = destinations
        .iter()
        .filter(|(_, family)| *family == preferred);
    let mut other_group = destinations
        .iter()
        .filter(|(_, family)| *family != preferred);
    let mut addresses = Vec::new();
    loop {
        let first = preferred_group.next();
        let second = other_group.next();
        if first.is_none() && second.is_none() {
            break;
        }
        if let Some((text, _)) = first {
            addresses.push(text.clone());
        }
        if let Some((text, _)) = second {
            addresses.push(text.clone());
        }
    }
    addresses
}

/// The error for a lookup that produced no usable address.
fn no_destination_error(
    context: &mut NativeContext<'_>,
    owner: RootId,
    ip: RootId,
    first: Option<(RootId, RootId)>,
) -> Result<RootId, RootedError> {
    let (ip, family) = match first {
        Some(first) => first,
        None => {
            let first = get(context, ip, "0")?;
            (
                get(context, first, "address")?,
                get(context, first, "family")?,
            )
        }
    };
    let valid_ip = context
        .string_text(ip)?
        .is_some_and(|text| net_shared_vm::parse_ip(&text).is_some());
    if valid_ip {
        invalid_family(context, owner, family)
    } else {
        invalid_ip(context, ip)
    }
}

/// Hands the resolved addresses to the pending TCP connect.
fn connect_lookup(
    context: &mut NativeContext<'_>,
    owner: RootId,
    id: u64,
    addresses: Vec<String>,
) -> Result<(), RootedError> {
    let port = get(context, owner, "port")?;
    let port = context
        .rooted_value(port)
        .and_then(|value| value.as_number())
        .ok_or_else(|| RootedError::host("lookup port missing"))? as u16;
    let options = get(context, owner, "options")?;
    let (local_address, local_port) =
        super::net_options_shared_vm::connect_source(context, options)?;
    let state = node_state(context);
    net_shared_vm::connect_resolved(
        &mut state.borrow_mut().tcp,
        id,
        addresses,
        port,
        local_address,
        local_port,
    )
    .map_err(RootedError::host)?;
    Ok(())
}

pub(crate) fn result(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let owner = context.host_function_data()?;
    let socket = get(context, owner, "socket")?;
    let host = get(context, owner, "host")?;
    let id_root = get(context, owner, "id")?;
    let id = context
        .rooted_value(id_root)
        .and_then(|value| value.as_number())
        .ok_or_else(|| RootedError::host("lookup owner missing"))? as u64;
    let all_root = get(context, owner, "all")?;
    let all = context.truthy_rooted(all_root)?;
    let undefined = context.undefined();
    let delivery = Delivery {
        socket,
        host,
        owner,
        id,
        all,
        error: args.first().copied().unwrap_or(undefined),
        ip: args.get(1).copied().unwrap_or(undefined),
        family: args.get(2).copied().unwrap_or(undefined),
        undefined,
    };
    if let Some(done) = initial_gate(context, &delivery)? {
        return Ok(done);
    }
    let collected = if all {
        collect_all(context, &delivery)?
    } else {
        Some(collect_single(context, &delivery)?)
    };
    let Some(collected) = collected else {
        return Ok(undefined);
    };
    if collected.destinations.is_empty() {
        let error = no_destination_error(context, owner, delivery.ip, collected.first)?;
        return fail(context, socket, error);
    }
    let addresses = interleave_by_family(&collected.destinations);
    connect_lookup(context, owner, id, addresses)?;
    Ok(undefined)
}

pub(crate) fn error(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let socket = args[0];
    let error = args[1];
    let destroy = get(context, socket, "destroy")?;
    context.call_rooted(destroy, socket, &[error])?;
    Ok(context.undefined())
}

pub(crate) fn get_default(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let enabled = node_state(context).borrow().net.auto_select_family;
    Ok(context.boolean(enabled))
}
pub(crate) fn set_default(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let value = args.first().copied().unwrap_or_else(|| context.undefined());
    let Some(enabled) = context
        .rooted_value(value)
        .and_then(|value| value.as_bool())
    else {
        let error = super::util_shared_vm::argument_type_error(context, value, "value", "boolean")?;
        return Err(super::net_options_shared_vm::validator_error(
            context,
            error,
            crate::modules::codes::INVALID_ARG_TYPE,
        )?);
    };
    node_state(context).borrow_mut().net.auto_select_family = enabled;
    Ok(context.undefined())
}
