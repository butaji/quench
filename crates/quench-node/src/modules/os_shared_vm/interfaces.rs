//! `os.networkInterfaces()`: the sysinfo address records of non-macOS hosts, and the binding's
//! grouped records on Unix.
use super::*;
#[cfg(not(target_os = "macos"))]
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// `osNetworkInterfaces`: the interface table, from sysinfo or the binding.
pub(crate) fn network_interfaces_operation(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    #[cfg(target_os = "macos")]
    {
        network_interfaces(context)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let result = context.null_object_rooted()?;
        let networks = sysinfo::Networks::new_with_refreshed_list();
        for (name, network) in networks.list() {
            let mut addresses = Vec::new();
            for subnet in network.ip_networks() {
                let mac = network.mac_address().to_string();
                addresses.push(interface_entry(context, subnet.addr, subnet.prefix, &mac)?);
            }
            let addresses = context.array_rooted(&addresses)?;
            set_checked(context, result, name, addresses, OS_INSTALL_OWNER)?;
        }
        Ok(result)
    }
}

/// One sysinfo address of an interface: its address, netmask, family, MAC, loopback flag, CIDR
/// and a zero scope.
#[cfg(not(target_os = "macos"))]
fn interface_entry(
    context: &mut NativeContext<'_>,
    address: IpAddr,
    prefix: u8,
    mac: &str,
) -> Result<RootId, RootedError> {
    let netmask = netmask_of(address, prefix);
    let entry = context.object_rooted()?;
    set_address_fields(context, entry, address, &netmask, mac)?;
    set_checked_string(
        context,
        entry,
        "cidr",
        &format!("{address}/{prefix}"),
        OS_INSTALL_OWNER,
    )?;
    set_number(context, entry, "scopeid", 0.0)?;
    Ok(entry)
}

/// The identity fields of a sysinfo address record: address, family, netmask, MAC and the
/// loopback flag.
#[cfg(not(target_os = "macos"))]
fn set_address_fields(
    context: &mut NativeContext<'_>,
    entry: RootId,
    address: IpAddr,
    netmask: &IpAddr,
    mac: &str,
) -> Result<(), RootedError> {
    set_checked_string(
        context,
        entry,
        "address",
        &address.to_string(),
        OS_INSTALL_OWNER,
    )?;
    set_checked_string(
        context,
        entry,
        "family",
        if address.is_ipv4() { "IPv4" } else { "IPv6" },
        OS_INSTALL_OWNER,
    )?;
    set_checked_string(
        context,
        entry,
        "netmask",
        &netmask.to_string(),
        OS_INSTALL_OWNER,
    )?;
    set_checked_string(context, entry, "mac", mac, OS_INSTALL_OWNER)?;
    set_bool(context, entry, "internal", address.is_loopback())
}

/// The netmask of a sysinfo address: the prefix's ones, in the address's family.
#[cfg(not(target_os = "macos"))]
fn netmask_of(address: IpAddr, prefix: u8) -> IpAddr {
    match address {
        IpAddr::V4(_) => IpAddr::V4(Ipv4Addr::from(mask4(prefix))),
        IpAddr::V6(_) => IpAddr::V6(Ipv6Addr::from(mask6(prefix))),
    }
}

#[cfg(not(target_os = "macos"))]
fn mask4(prefix: u8) -> u32 {
    if prefix == 0 {
        0
    } else {
        u32::MAX << (u32::BITS - u32::from(prefix).min(u32::BITS))
    }
}

#[cfg(not(target_os = "macos"))]
fn mask6(prefix: u8) -> u128 {
    if prefix == 0 {
        0
    } else {
        u128::MAX << (u128::BITS - u32::from(prefix).min(u128::BITS))
    }
}

#[cfg(not(target_os = "macos"))]
fn set_bool(
    context: &mut NativeContext<'_>,
    object: RootId,
    name: &str,
    value: bool,
) -> Result<(), RootedError> {
    let value = context.boolean(value);
    set_checked(context, object, name, value, OS_INSTALL_OWNER)
}

/// `getInterfaceAddresses` reports each address as this many consecutive fields.
#[cfg(unix)]
pub(crate) const INTERFACE_FIELDS: usize = 7;

/// `getInterfaceAddresses` marks an address without an IPv6 scope with this scope.
#[cfg(unix)]
pub(crate) const NO_SCOPE: f64 = -1.0;

/// `os.networkInterfaces()`: the binding's seven-field records grouped by interface name.
#[cfg(unix)]
pub(super) fn network_interfaces(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    let records = checked(
        context,
        crate::modules::os_binding_shared_vm::interfaces,
        &[],
    )?;
    let fields = context.array_like_values_rooted(records)?;
    let result = context.object_rooted()?;
    for [name, address, netmask, family, mac, internal, scope] in
        fields.as_chunks::<INTERFACE_FIELDS>().0
    {
        let entry = context.object_rooted()?;
        for (key, value) in [
            ("address", *address),
            ("netmask", *netmask),
            ("family", *family),
            ("mac", *mac),
            ("internal", *internal),
        ] {
            set_checked(context, entry, key, value, OS_INSTALL_OWNER)?;
        }
        let address_text = context.to_string(*address)?;
        let netmask_text = context.to_string(*netmask)?;
        let family_text = context.to_string(*family)?;
        let cidr = match cidr(&address_text, &netmask_text, &family_text) {
            Some(cidr) => context.string_rooted(&cidr),
            None => context.null(),
        };
        set_checked(context, entry, "cidr", cidr, OS_INSTALL_OWNER)?;
        if context.to_number(*scope)? != NO_SCOPE {
            set_checked(context, entry, "scopeid", *scope, OS_INSTALL_OWNER)?;
        }
        add_interface_entry(context, result, *name, entry)?;
    }
    Ok(result)
}

/// Appends an address record to its interface's list, creating the list on first use.
#[cfg(unix)]
fn add_interface_entry(
    context: &mut NativeContext<'_>,
    result: RootId,
    name: RootId,
    entry: RootId,
) -> Result<(), RootedError> {
    let existing = context.get_property_rooted(result, name)?;
    if context.is_array_rooted(existing)? {
        let length = context.get_named_property_rooted(existing, quench_runtime::static_name!("length"))?;
        context.set_property_rooted(existing, length, entry, existing)?;
    } else {
        let list = context.array_rooted(&[entry])?;
        context.set_property_rooted(result, name, list, result)?;
    }
    Ok(())
}

/// The radix of an IPv4 netmask's decimal groups.
#[cfg(unix)]
const IPV4_RADIX: u32 = 10;
/// The radix of an IPv6 netmask's hexadecimal groups.
#[cfg(unix)]
const IPV6_RADIX: u32 = 16;

/// `getCIDR`: the prefix length of a contiguous netmask, `None` for any other mask.
#[cfg(unix)]
fn cidr(address: &str, netmask: &str, family: &str) -> Option<String> {
    let (separator, radix, group_bits) = if family == "IPv6" {
        (':', IPV6_RADIX, u16::BITS)
    } else {
        ('.', IPV4_RADIX, u8::BITS)
    };
    let mut ones = 0;
    let mut zeros = false;
    for part in netmask.split(separator).filter(|part| !part.is_empty()) {
        if zeros {
            if part != "0" {
                return None;
            }
            continue;
        }
        let bits = u32::from_str_radix(part, radix).ok()?;
        let count = bits.count_ones();
        ones += count;
        if count != group_bits {
            if format!("{bits:b}").contains("01") {
                return None;
            }
            zeros = true;
        }
    }
    Some(format!("{address}/{ones}"))
}
