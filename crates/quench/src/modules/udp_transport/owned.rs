//! Descriptor lifetime: closing an endpoint, and descriptors admitted over SCM_RIGHTS.

use super::*;

impl<T> Drop for Endpoint<T> {
    fn drop(&mut self) {
        if let Some(owner) = self.socket.take() {
            owner.socket.borrow_mut().take();
        }
    }
}

#[cfg(unix)]
impl<T> Endpoint<T> {
    /// Pin an admitted SCM_RIGHTS send independently of subsequent wrapper
    /// close. This duplicates a real kernel descriptor solely for transfer.
    pub(crate) fn duplicate_descriptor(&self) -> io::Result<std::os::fd::OwnedFd> {
        use std::os::fd::AsFd;
        self.socket()?.as_fd().try_clone_to_owned()
    }
    /// A received SCM_RIGHTS descriptor is already owned by this process;
    /// every unsuccessful adoption drops it exactly once.
    pub(crate) fn adopt_owned_descriptor(&mut self, fd: std::os::fd::OwnedFd) -> io::Result<()> {
        use std::os::fd::AsRawFd;
        if self.socket.is_some() {
            return Err(io::Error::from_raw_os_error(libc::EBUSY));
        }
        if crate::modules::fd_handle_type::guess(fd.as_raw_fd())
            != crate::modules::fd_handle_type::Kind::Udp
        {
            return Err(io::Error::from_raw_os_error(libc::EINVAL));
        }
        let socket = UdpSocket::from(fd);
        socket.set_nonblocking(true)?;
        socket2::SockRef::from(&socket).set_reuse_address(true)?;
        self.socket = Some(Descriptor::new(socket));
        Ok(())
    }
}
