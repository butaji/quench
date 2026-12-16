//! Cancelling a child: a kernel process identity on Linux, else the owned child's waiter channel.
use super::*;

/// Cancellation owns a kernel process identity on Linux. The owned-Child channel
/// fallback is retained on other platforms and kernels denying pidfd_open.
pub(crate) enum Cancellation {
    #[cfg(target_os = "linux")]
    PidFd(std::os::fd::OwnedFd),
    OwnedChild(mpsc::Sender<()>),
}
impl Cancellation {
    pub(super) fn new(pid: u32) -> (Self, Option<mpsc::Receiver<()>>) {
        #[cfg(target_os = "linux")]
        {
            use std::os::fd::FromRawFd;
            // Called while this thread still owns the unreaped Child, before
            // starting its waiter. PID reuse is therefore impossible here.
            let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0u32) };
            if fd >= 0 {
                let fd = unsafe { std::os::fd::OwnedFd::from_raw_fd(fd as i32) };
                return (Self::PidFd(fd), None);
            }
        }
        #[cfg(not(target_os = "linux"))]
        let _ = pid;
        let (sender, receiver) = mpsc::channel();
        (Self::OwnedChild(sender), Some(receiver))
    }

    pub(super) fn cancel(&self) -> std::io::Result<()> {
        match self {
            #[cfg(target_os = "linux")]
            Self::PidFd(fd) => {
                use std::os::fd::AsRawFd;
                let result = unsafe {
                    libc::syscall(
                        libc::SYS_pidfd_send_signal,
                        fd.as_raw_fd(),
                        libc::SIGKILL,
                        std::ptr::null::<libc::siginfo_t>(),
                        0u32,
                    )
                };
                if result < 0 {
                    Err(std::io::Error::last_os_error())
                } else {
                    Ok(())
                }
            }
            Self::OwnedChild(sender) => sender.send(()).map_err(|_| {
                std::io::Error::new(std::io::ErrorKind::BrokenPipe, "child waiter has exited")
            }),
        }
    }
}
