//! Multicast group membership, ASM and SSM, of a UDP endpoint.

use super::*;
use std::net::{Ipv4Addr, SocketAddrV4, SocketAddrV6};

#[derive(Clone, Copy)]
pub(crate) enum Membership {
    Join,
    Leave,
}
impl<T> Endpoint<T> {
    pub(crate) fn membership(
        &mut self,
        group: &str,
        interface: Option<&str>,
        source: Option<&str>,
        action: Membership,
    ) -> io::Result<()> {
        let group =
            numeric_address(group, 0, false).or_else(|_| numeric_address(group, 0, true))?;
        let source = source
            .map(|text| numeric_address(text, 0, group.is_ipv6()))
            .transpose()?;
        self.deferred_bind(group.is_ipv6())?;
        let interface = interface
            .map(|text| numeric_address(text, 0, group.is_ipv6()))
            .transpose()?;
        let socket = self.socket()?;
        let socket = socket2::SockRef::from(&*socket);
        match group {
            SocketAddr::V4(group) => ipv4_membership(socket, group, interface, source, action),
            SocketAddr::V6(group) => ipv6_membership(socket, group, interface, source, action),
        }
    }
}

fn ipv4_membership(
    socket: socket2::SockRef<'_>,
    group: SocketAddrV4,
    interface: Option<SocketAddr>,
    source: Option<SocketAddr>,
    action: Membership,
) -> io::Result<()> {
    let interface = match interface {
        Some(SocketAddr::V4(a)) => *a.ip(),
        _ => Ipv4Addr::UNSPECIFIED,
    };
    match (source, action) {
        (Some(SocketAddr::V4(source)), Membership::Join) => {
            socket.join_ssm_v4(source.ip(), group.ip(), &interface)
        }
        (Some(SocketAddr::V4(source)), Membership::Leave) => {
            socket.leave_ssm_v4(source.ip(), group.ip(), &interface)
        }
        (_, Membership::Join) => socket.join_multicast_v4(group.ip(), &interface),
        (_, Membership::Leave) => socket.leave_multicast_v4(group.ip(), &interface),
    }
}

fn ipv6_membership(
    socket: socket2::SockRef<'_>,
    group: SocketAddrV6,
    interface: Option<SocketAddr>,
    source: Option<SocketAddr>,
    action: Membership,
) -> io::Result<()> {
    let interface = match interface {
        Some(SocketAddr::V6(a)) => a.scope_id(),
        _ => 0,
    };
    match source {
        Some(SocketAddr::V6(source)) => {
            ipv6_source_membership(socket, interface, group, source, action)
        }
        _ => match action {
            Membership::Join => socket.join_multicast_v6(group.ip(), interface),
            Membership::Leave => socket.leave_multicast_v6(group.ip(), interface),
        },
    }
}

#[cfg(target_os = "linux")]
#[repr(C)]
struct SourceGroup {
    interface: u32,
    group: libc::sockaddr_storage,
    source: libc::sockaddr_storage,
}

#[cfg(target_os = "linux")]
fn ipv6_source_membership(
    socket: socket2::SockRef<'_>,
    interface: u32,
    group: SocketAddrV6,
    source: SocketAddrV6,
    action: Membership,
) -> io::Result<()> {
    use std::os::fd::AsRawFd;
    let request = SourceGroup {
        interface,
        group: sockaddr_storage_v6(group),
        source: sockaddr_storage_v6(source),
    };
    let option = match action {
        Membership::Join => libc::MCAST_JOIN_SOURCE_GROUP,
        Membership::Leave => libc::MCAST_LEAVE_SOURCE_GROUP,
    };
    let result = unsafe {
        libc::setsockopt(
            socket.as_raw_fd(),
            libc::IPPROTO_IPV6,
            option,
            (&request as *const SourceGroup).cast(),
            std::mem::size_of_val(&request) as libc::socklen_t,
        )
    };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(target_os = "linux")]
fn sockaddr_storage_v6(value: SocketAddrV6) -> libc::sockaddr_storage {
    let mut storage = unsafe { std::mem::zeroed::<libc::sockaddr_storage>() };
    let address = libc::sockaddr_in6 {
        sin6_family: libc::AF_INET6 as libc::sa_family_t,
        sin6_port: 0,
        sin6_flowinfo: 0,
        sin6_addr: libc::in6_addr {
            s6_addr: value.ip().octets(),
        },
        sin6_scope_id: value.scope_id(),
    };
    unsafe {
        std::ptr::write(
            (&mut storage as *mut libc::sockaddr_storage).cast::<libc::sockaddr_in6>(),
            address,
        )
    };
    storage
}

#[cfg(not(target_os = "linux"))]
fn ipv6_source_membership(
    _: socket2::SockRef<'_>,
    _: u32,
    _: SocketAddrV6,
    _: SocketAddrV6,
    _: Membership,
) -> io::Result<()> {
    Err(io::Error::from_raw_os_error(libc::ENOTSUP))
}
