//! Deferred binding and the outgoing multicast interface of a UDP endpoint.

use super::*;

impl<T> Endpoint<T> {
    pub(super) fn deferred_bind(&mut self, ipv6: bool) -> io::Result<()> {
        let unbound = { self.ensure_socket(ipv6)?.local_addr()?.port() == 0 };
        if unbound {
            self.bind(unspecified_address(ipv6), REUSE_ADDR)?;
        }
        Ok(())
    }
    pub(crate) fn multicast_interface(&self, interface: Option<&str>) -> io::Result<()> {
        let address = match interface {
            Some(text) => {
                numeric_address(text, 0, false).or_else(|_| numeric_address(text, 0, true))?
            }
            None => unspecified_address(self.address(false).is_ok_and(|a| a.is_ipv6())),
        };
        let socket = self.socket()?;
        let socket = socket2::SockRef::from(&*socket);
        match address {
            SocketAddr::V4(address) => socket.set_multicast_if_v4(address.ip()),
            SocketAddr::V6(address) => socket.set_multicast_if_v6(address.scope_id()),
        }
    }
}
