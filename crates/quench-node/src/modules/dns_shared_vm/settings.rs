//! A `ChannelWrap`'s configured servers and local addresses, read and set through the channel's
//! id.

use super::*;
use crate::modules::node_errors_shared_vm::{throw_plain_coded, ErrorClass};

/// The address family a `setServers` entry names.
const FAMILY_IPV4: i32 = 4;
/// The argument of `setLocalAddress` that holds the optional secondary address.
const SECONDARY_ADDRESS_ARG: usize = 2;

/// `getServers()`: `[address, port]` pairs.
pub(crate) fn get_servers(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let servers = with_channel(c, args, |config| config.servers.clone())?;
    let mut pairs = Vec::with_capacity(servers.len());
    for server in servers {
        let address = c.string_rooted(&system::ip_text(server.address));
        let port = c.number(f64::from(server.port));
        pairs.push(c.array_rooted(&[address, port])?);
    }
    c.array_rooted(&pairs)
}

/// `setServers([[family, address, port], ...])`: 0, Node's pending-queries status, or
/// c-ares' bad-string status.
pub(crate) fn set_servers(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let id = channel_id(c, args)?;
    let busy = state(c)
        .borrow()
        .modules
        .dns_channels
        .pending
        .values()
        .any(|pending| pending.channel == id);
    if busy {
        return Ok(c.number(f64::from(answers::SET_SERVERS_PENDING)));
    }
    let list = arg(c, args, 1);
    let key = c.string_rooted("length");
    let length = c.get_property_rooted(list, key)?;
    let length = c.to_number(length)? as usize;
    let mut servers = Vec::with_capacity(length);
    for index in 0..length {
        let Some(server) = server_entry(c, list, index)? else {
            return Ok(c.number(Status::BadStr as i32 as f64));
        };
        servers.push(server);
    }
    with_channel(c, args, |config| config.servers = servers)?;
    Ok(c.number(0.0))
}

/// The `index`th `setServers` entry, `[family, address, port]`; `None` when its address does
/// not parse as the family it names.
fn server_entry(
    c: &mut Context<'_>,
    list: RootId,
    index: usize,
) -> Result<Option<transport::Server>, RootedError> {
    let key = c.string_rooted(&index.to_string());
    let entry = c.get_property_rooted(list, key)?;
    let mut family: f64 = 0.0;
    let mut address = String::new();
    let mut port: f64 = 0.0;
    for (slot, name) in ["0", "1", "2"].into_iter().enumerate() {
        let key = c.string_rooted(name);
        let value = c.get_property_rooted(entry, key)?;
        match slot {
            0 => family = c.to_number(value)?,
            1 => address = c.to_string(value)?,
            _ => port = c.to_number(value)?,
        }
    }
    let parsed = system::parse_ip(&address).filter(|parsed| match family as i32 {
        FAMILY_IPV4 => parsed.is_ipv4(),
        _ => parsed.is_ipv6(),
    });
    Ok(parsed.map(|address| transport::Server {
        address,
        port: port as u16,
    }))
}

/// `setLocalAddress(primary[, secondary])`: one address per family; a missing family
/// binds to any address.
pub(crate) fn set_local_address(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let primary = text(c, args, 1)?;
    let Some(primary) = system::parse_ip(&primary) else {
        return Err(invalid_argument(c, "Invalid IP address."));
    };
    let value = arg(c, args, SECONDARY_ADDRESS_ARG);
    let secondary = secondary_address(c, value, primary)?;
    with_channel(c, args, |config| {
        config.local_v4 = None;
        config.local_v6 = None;
        for address in [Some(primary), secondary].into_iter().flatten() {
            match address {
                IpAddr::V4(address) => config.local_v4 = Some(address),
                IpAddr::V6(address) => config.local_v6 = Some(address),
            }
        }
    })?;
    Ok(c.undefined())
}

/// The optional secondary address of `setLocalAddress`, which must name the other family from
/// `primary`.
fn secondary_address(
    c: &mut Context<'_>,
    value: RootId,
    primary: IpAddr,
) -> Result<Option<IpAddr>, RootedError> {
    if c.rooted_value(value).is_some_and(Value::is_undefined) {
        return Ok(None);
    }
    let text = c.to_string(value)?;
    match system::parse_ip(&text) {
        Some(address) if address.is_ipv4() == primary.is_ipv4() => {
            let message = if primary.is_ipv4() {
                "Cannot specify two IPv4 addresses."
            } else {
                "Cannot specify two IPv6 addresses."
            };
            Err(invalid_argument(c, message))
        }
        Some(address) => Ok(Some(address)),
        None => Err(invalid_argument(c, "Invalid IP address.")),
    }
}

/// The `TypeError` a rejected `setLocalAddress` argument throws.
fn invalid_argument(c: &mut Context<'_>, message: &str) -> RootedError {
    throw_plain_coded(
        c,
        ErrorClass::TypeError,
        crate::modules::codes::INVALID_ARG_VALUE,
        message,
    )
}
