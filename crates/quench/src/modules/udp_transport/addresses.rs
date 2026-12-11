//! Numeric address text and its display: libuv's IP parsing and Node's scoped IPv6 names.

use super::*;

/// libuv uv_ip[46]_addr, including Unix interface-name scope resolution.
pub(crate) fn numeric_address(text: &str, port: u16, ipv6: bool) -> io::Result<SocketAddr> {
    let invalid = || io::Error::from_raw_os_error(libc::EINVAL);
    let (literal, zone) = if ipv6 {
        text.split_once('%')
            .map_or((text, None), |(ip, zone)| (ip, Some(zone)))
    } else {
        (text, None)
    };
    let ip = literal.parse::<std::net::IpAddr>().map_err(|_| invalid())?;
    match ip {
        std::net::IpAddr::V4(ip) if !ipv6 => Ok(SocketAddr::from((ip, port))),
        std::net::IpAddr::V6(ip) if ipv6 => {
            let scope = if let Some(zone) = zone {
                #[cfg(unix)]
                {
                    std::ffi::CString::new(zone)
                        .map_or(0, |name| unsafe { libc::if_nametoindex(name.as_ptr()) })
                }
                #[cfg(not(unix))]
                {
                    zone.parse::<u32>().unwrap_or(0)
                }
            } else {
                0
            };
            Ok(SocketAddr::V6(std::net::SocketAddrV6::new(
                ip, port, 0, scope,
            )))
        }
        _ => Err(invalid()),
    }
}

/// The wildcard address of a family on port 0: the bind target that lets the kernel choose.
pub(super) fn unspecified_address(ipv6: bool) -> SocketAddr {
    if ipv6 {
        SocketAddr::from((std::net::Ipv6Addr::UNSPECIFIED, 0))
    } else {
        SocketAddr::from((std::net::Ipv4Addr::UNSPECIFIED, 0))
    }
}

/// Node's numeric address projection retains the actual IPv6 interface scope.
pub(crate) fn display_ip(address: SocketAddr) -> String {
    let ip = address.ip().to_string();
    let SocketAddr::V6(address) = address else {
        return ip;
    };
    let index = address.scope_id();
    if index == 0 {
        return ip;
    }
    #[cfg(unix)]
    let scope = {
        let mut name = [0 as libc::c_char; libc::IF_NAMESIZE];
        let result = unsafe { libc::if_indextoname(index, name.as_mut_ptr()) };
        if result.is_null() {
            index.to_string()
        } else {
            unsafe { std::ffi::CStr::from_ptr(result) }
                .to_string_lossy()
                .into_owned()
        }
    };
    #[cfg(not(unix))]
    let scope = index.to_string();
    format!("{ip}%{scope}")
}
