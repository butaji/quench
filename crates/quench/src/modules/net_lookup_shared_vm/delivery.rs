//! The lookup callback: gates on the socket's state, gathers the resolved
//! addresses and hands them to the pending TCP connect.
use super::*;

/// Argument position of the address family in a lookup callback.
const ADDRESS_FAMILY_ARGUMENT: usize = 2;

/// One lookup callback: the owner's state and the callback arguments.
struct Delivery {
    socket: RootId,
    host: RootId,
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
        super::super::net_options_shared_vm::connect_source(context, options)?;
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
    let delivery = read_delivery(context, owner, args)?;
    if let Some(done) = initial_gate(context, &delivery)? {
        return Ok(done);
    }
    let collected = if delivery.all {
        collect_all(context, &delivery)?
    } else {
        Some(collect_single(context, &delivery)?)
    };
    let Some(collected) = collected else {
        return Ok(delivery.undefined);
    };
    if collected.destinations.is_empty() {
        let error = no_destination_error(context, owner, delivery.ip, collected.first)?;
        return fail(context, delivery.socket, error);
    }
    let addresses = interleave_by_family(&collected.destinations);
    connect_lookup(context, owner, delivery.id, addresses)?;
    Ok(delivery.undefined)
}

/// The lookup state a callback reads back from its owner, plus the callback arguments.
fn read_delivery(
    context: &mut NativeContext<'_>,
    owner: RootId,
    args: &[RootId],
) -> Result<Delivery, RootedError> {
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
    Ok(Delivery {
        socket,
        host,
        id,
        all,
        error: args.first().copied().unwrap_or(undefined),
        ip: args.get(1).copied().unwrap_or(undefined),
        family: args
            .get(ADDRESS_FAMILY_ARGUMENT)
            .copied()
            .unwrap_or(undefined),
        undefined,
    })
}
