//! Integration draft: OS getaddrinfo backend for cares_wrap.getaddrinfo.
//! Uses the existing quench libc dependency; no guest JS or Node subprocess.
use std::{
    ffi::CString,
    io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
    ptr,
};
#[derive(Clone, Copy, Debug)]
pub enum Family {
    Any,
    V4,
    V6,
}
#[derive(Clone, Copy, Debug)]
pub enum Order {
    Verbatim,
    V4First,
    V6First,
}
#[derive(Debug)]
pub enum ResolveError {
    InteriorNul,
    NoData,
    /// A failed `getaddrinfo` call whose platform code has a name.
    Gai(GaiCode),
    /// `EAI_SYSTEM`, with the errno the failed call left.
    System(Option<i32>),
    /// A platform code outside the named set.
    Unrecognized,
}

/// The named `getaddrinfo` failure codes, as this platform defines them.
#[derive(Clone, Copy, Debug)]
pub enum GaiCode {
    AddrFamily,
    Again,
    BadFlags,
    Canceled,
    Fail,
    Family,
    Memory,
    NoName,
    Overflow,
    Service,
    SockType,
}

mod native {
    include!("dns_native_eai.rs");
}
struct AddressList(*mut libc::addrinfo);
impl Drop for AddressList {
    fn drop(&mut self) {
        unsafe { libc::freeaddrinfo(self.0) }
    }
}
/// `ascii_hostname` is the IDNA ASCII output produced by the host boundary.
/// `hints` must be validated against this platform's supported AI_* flags there.
pub fn resolve(
    ascii_hostname: &str,
    family: Family,
    hints: i32,
    order: Order,
) -> Result<Vec<IpAddr>, ResolveError> {
    let list = query(ascii_hostname, family, hints)?;
    let mut addresses = list.addresses();
    // Stable partition matches Node's two passes, preserving duplicates and OS order.
    match order {
        Order::Verbatim => {}
        Order::V4First => addresses.sort_by_key(IpAddr::is_ipv6),
        Order::V6First => addresses.sort_by_key(IpAddr::is_ipv4),
    }
    if addresses.is_empty() {
        Err(ResolveError::NoData)
    } else {
        Ok(addresses)
    }
}

fn query(ascii_hostname: &str, family: Family, hints: i32) -> Result<AddressList, ResolveError> {
    let hostname = CString::new(ascii_hostname).map_err(|_| ResolveError::InteriorNul)?;
    let mut options: libc::addrinfo = unsafe { std::mem::zeroed() };
    options.ai_family = match family {
        Family::Any => libc::AF_UNSPEC,
        Family::V4 => libc::AF_INET,
        Family::V6 => libc::AF_INET6,
    };
    options.ai_socktype = libc::SOCK_STREAM;
    options.ai_flags = hints;
    let mut head = ptr::null_mut();
    let status = unsafe { libc::getaddrinfo(hostname.as_ptr(), ptr::null(), &options, &mut head) };
    if status != 0 {
        return Err(gai_error(status));
    }
    Ok(AddressList(head))
}

impl AddressList {
    fn addresses(&self) -> Vec<IpAddr> {
        let mut addresses = Vec::new();
        let mut cursor = self.0;
        while !cursor.is_null() {
            let item = unsafe { &*cursor };
            addresses.extend(socket_address(item));
            cursor = item.ai_next;
        }
        addresses
    }
}

fn socket_address(item: &libc::addrinfo) -> Option<IpAddr> {
    if item.ai_addr.is_null() {
        return None;
    }
    match item.ai_family {
        libc::AF_INET if item.ai_addrlen as usize >= std::mem::size_of::<libc::sockaddr_in>() => {
            let socket = unsafe { &*(item.ai_addr as *const libc::sockaddr_in) };
            Some(IpAddr::V4(Ipv4Addr::from(
                socket.sin_addr.s_addr.to_ne_bytes(),
            )))
        }
        libc::AF_INET6 if item.ai_addrlen as usize >= std::mem::size_of::<libc::sockaddr_in6>() => {
            let socket = unsafe { &*(item.ai_addr as *const libc::sockaddr_in6) };
            Some(IpAddr::V6(Ipv6Addr::from(socket.sin6_addr.s6_addr)))
        }
        _ => None,
    }
}

/// The named `getaddrinfo` codes and the classification each one takes.
const NAMED_GAI_CODES: [(i32, GaiCode); 11] = [
    (native::EAI_ADDRFAMILY, GaiCode::AddrFamily),
    (native::EAI_AGAIN, GaiCode::Again),
    (native::EAI_BADFLAGS, GaiCode::BadFlags),
    (native::EAI_CANCELED, GaiCode::Canceled),
    (native::EAI_FAIL, GaiCode::Fail),
    (native::EAI_FAMILY, GaiCode::Family),
    (native::EAI_MEMORY, GaiCode::Memory),
    (native::EAI_NONAME, GaiCode::NoName),
    (native::EAI_OVERFLOW, GaiCode::Overflow),
    (native::EAI_SERVICE, GaiCode::Service),
    (native::EAI_SOCKTYPE, GaiCode::SockType),
];

/// Classifies a nonzero `getaddrinfo` return code.
pub fn gai_error(code: i32) -> ResolveError {
    match code {
        native::EAI_NODATA => ResolveError::NoData,
        // Preserve errno before another system call can overwrite it.
        libc::EAI_SYSTEM => ResolveError::System(io::Error::last_os_error().raw_os_error()),
        _ => NAMED_GAI_CODES
            .iter()
            .find(|(named, _)| *named == code)
            .map_or(ResolveError::Unrecognized, |&(_, named)| {
                ResolveError::Gai(named)
            }),
    }
}
