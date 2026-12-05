//! Network interface records of `os.networkInterfaces()`: the address families, the MAC
//! addresses per interface and the native list walk.
use super::*;

struct InterfaceList(*mut libc::ifaddrs);
impl Drop for InterfaceList {
    fn drop(&mut self) {
        unsafe { libc::freeifaddrs(self.0) };
    }
}

/// libuv exposes exactly the six Ethernet address bytes.
const LINK_LAYER_ADDRESS_BYTES: usize = 6;
/// libuv reports only interfaces that are up and have allocated resources.
const REQUIRED_INTERFACE_FLAGS: libc::c_uint = (libc::IFF_UP | libc::IFF_RUNNING) as libc::c_uint;
/// Node omits `scopeid` for addresses that carry no IPv6 scope.
const NO_INTERFACE_SCOPE: f64 = -1.0;

/// One interface address in Node's flat seven-field record order.
struct InterfaceAddress<'a> {
    name: &'a [u8],
    address: String,
    netmask: String,
    family: &'static str,
    mac: [u8; LINK_LAYER_ADDRESS_BYTES],
    internal: bool,
    scope: f64,
}

fn interface_name(entry: &libc::ifaddrs) -> &[u8] {
    unsafe { CStr::from_ptr(entry.ifa_name) }.to_bytes()
}

fn interface_family(entry: &libc::ifaddrs) -> libc::c_int {
    unsafe { (*entry.ifa_addr).sa_family as libc::c_int }
}

fn interface_is_reportable(entry: &libc::ifaddrs) -> bool {
    entry.ifa_flags & REQUIRED_INTERFACE_FLAGS == REQUIRED_INTERFACE_FLAGS
}

fn interface_is_internal(entry: &libc::ifaddrs) -> bool {
    entry.ifa_flags & libc::IFF_LOOPBACK as libc::c_uint != 0
}

unsafe fn ipv4_text(interface: *const libc::sockaddr) -> String {
    if interface.is_null() {
        return std::net::Ipv4Addr::UNSPECIFIED.to_string();
    }
    let interface = unsafe { &*interface.cast::<libc::sockaddr_in>() };
    std::net::Ipv4Addr::from(interface.sin_addr.s_addr.to_ne_bytes()).to_string()
}

unsafe fn ipv6_text(interface: *const libc::sockaddr) -> String {
    if interface.is_null() {
        return std::net::Ipv6Addr::UNSPECIFIED.to_string();
    }
    let interface = unsafe { &*interface.cast::<libc::sockaddr_in6>() };
    std::net::Ipv6Addr::from(interface.sin6_addr.s6_addr).to_string()
}

fn mac_text(mac: [u8; LINK_LAYER_ADDRESS_BYTES]) -> String {
    mac.iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<Vec<_>>()
        .join(":")
}

/// Node's `os.networkInterfaces()` reads these records seven fields at a time.
fn push_interface_address(
    c: &mut Context<'_>,
    result: &mut Vec<RootId>,
    entry: InterfaceAddress<'_>,
) -> Result<(), RootedError> {
    result.extend([
        c.string_rooted(&String::from_utf8_lossy(entry.name)),
        c.string_rooted(&entry.address),
        c.string_rooted(&entry.netmask),
        c.string_rooted(entry.family),
        c.string_rooted(&mac_text(entry.mac)),
        c.boolean(entry.internal),
        c.number(entry.scope),
    ]);
    Ok(())
}

fn interface_list(
    c: &mut Context<'_>,
    args: &[RootId],
) -> Result<Option<InterfaceList>, RootedError> {
    let mut head = std::ptr::null_mut();
    if unsafe { libc::getifaddrs(&mut head) } != 0 {
        let errno = std::io::Error::last_os_error()
            .raw_os_error()
            .unwrap_or(libc::EIO);
        let ctx = arg(c, args, 0);
        system_error(c, ctx, errno, "uv_interface_addresses")?;
        return Ok(None);
    }
    Ok(Some(InterfaceList(head)))
}

#[cfg(target_os = "linux")]
define_os_fn!(interfaces, c, args, {
    let Some(list) = interface_list(c, args)? else {
        return Ok(c.undefined());
    };
    let head = list.0;
    let _list = list;
    let mut macs = std::collections::HashMap::new();
    let mut item = head;
    while let Some(entry) = unsafe { item.as_ref() } {
        item = entry.ifa_next;
        if entry.ifa_addr.is_null() || interface_family(entry) != libc::AF_PACKET {
            continue;
        }
        let address = unsafe { &*entry.ifa_addr.cast::<libc::sockaddr_ll>() };
        let mut mac = [0u8; LINK_LAYER_ADDRESS_BYTES];
        mac.copy_from_slice(&address.sll_addr[..LINK_LAYER_ADDRESS_BYTES]);
        macs.insert(interface_name(entry).to_vec(), mac);
    }
    let mut result = Vec::new();
    item = head;
    while let Some(entry) = unsafe { item.as_ref() } {
        item = entry.ifa_next;
        if entry.ifa_addr.is_null()
            || entry.ifa_netmask.is_null()
            || !interface_is_reportable(entry)
        {
            continue;
        }
        let (address, netmask, family, scope) = match interface_family(entry) {
            libc::AF_INET => (
                unsafe { ipv4_text(entry.ifa_addr) },
                unsafe { ipv4_text(entry.ifa_netmask) },
                "IPv4",
                NO_INTERFACE_SCOPE,
            ),
            libc::AF_INET6 => (
                unsafe { ipv6_text(entry.ifa_addr) },
                unsafe { ipv6_text(entry.ifa_netmask) },
                "IPv6",
                f64::from(unsafe { (*entry.ifa_addr.cast::<libc::sockaddr_in6>()).sin6_scope_id }),
            ),
            _ => continue,
        };
        let name = interface_name(entry);
        push_interface_address(
            c,
            &mut result,
            InterfaceAddress {
                name,
                address,
                netmask,
                family,
                mac: macs.get(name).copied().unwrap_or_default(),
                internal: interface_is_internal(entry),
                scope,
            },
        )?;
    }
    c.array_rooted(&result)
});

/// Darwin reports link-layer addresses as their own `AF_LINK` entries, where
/// `LLADDR` addresses the bytes that follow the interface name in `sdl_data`.
#[cfg(target_os = "macos")]
fn link_layer_address(link: &libc::sockaddr_dl) -> [u8; LINK_LAYER_ADDRESS_BYTES] {
    const SOCKADDR_DL_DATA_OFFSET: usize = std::mem::offset_of!(libc::sockaddr_dl, sdl_data);
    let mut mac = [0u8; LINK_LAYER_ADDRESS_BYTES];
    let recorded = usize::from(link.sdl_len)
        .saturating_sub(SOCKADDR_DL_DATA_OFFSET + usize::from(link.sdl_nlen));
    let copied = recorded.min(LINK_LAYER_ADDRESS_BYTES);
    unsafe {
        std::ptr::copy_nonoverlapping(
            link.sdl_data
                .as_ptr()
                .cast::<u8>()
                .add(usize::from(link.sdl_nlen)),
            mac.as_mut_ptr(),
            copied,
        );
    }
    mac
}

#[cfg(target_os = "macos")]
define_os_fn!(interfaces, c, args, {
    let Some(list) = interface_list(c, args)? else {
        return Ok(c.undefined());
    };
    let head = list.0;
    let _list = list;
    let mut macs = std::collections::HashMap::new();
    let mut item = head;
    while let Some(entry) = unsafe { item.as_ref() } {
        item = entry.ifa_next;
        if entry.ifa_addr.is_null() || interface_family(entry) != libc::AF_LINK {
            continue;
        }
        let link = unsafe { &*entry.ifa_addr.cast::<libc::sockaddr_dl>() };
        macs.insert(interface_name(entry).to_vec(), link_layer_address(link));
    }
    let mut result = Vec::new();
    item = head;
    while let Some(entry) = unsafe { item.as_ref() } {
        item = entry.ifa_next;
        if entry.ifa_addr.is_null() || !interface_is_reportable(entry) {
            continue;
        }
        let (address, netmask, family, scope) = match interface_family(entry) {
            libc::AF_INET => (
                unsafe { ipv4_text(entry.ifa_addr) },
                unsafe { ipv4_text(entry.ifa_netmask) },
                "IPv4",
                NO_INTERFACE_SCOPE,
            ),
            libc::AF_INET6 => (
                unsafe { ipv6_text(entry.ifa_addr) },
                unsafe { ipv6_text(entry.ifa_netmask) },
                "IPv6",
                f64::from(unsafe { (*entry.ifa_addr.cast::<libc::sockaddr_in6>()).sin6_scope_id }),
            ),
            // `AF_LINK` entries only carry the physical address materialised above.
            _ => continue,
        };
        let name = interface_name(entry);
        push_interface_address(
            c,
            &mut result,
            InterfaceAddress {
                name,
                address,
                netmask,
                family,
                mac: macs.get(name).copied().unwrap_or_default(),
                internal: interface_is_internal(entry),
                scope,
            },
        )?;
    }
    c.array_rooted(&result)
});
