//! Standard descriptors for executables that enter directly from the C runtime.

/// The standard descriptors.
#[cfg(unix)]
const STANDARD_STREAMS: libc::c_int = 3;

/// Opens `/dev/null` on each standard descriptor the process started without, as the Rust
/// runtime's start would (an entry that bypasses it calls this): a file opened later must not
/// take descriptor 1 and receive what the program prints.
#[cfg(unix)]
pub fn open_standard_streams() {
    let mut streams: [libc::pollfd; STANDARD_STREAMS as usize] =
        std::array::from_fn(|fd| libc::pollfd {
            fd: fd as libc::c_int,
            events: 0,
            revents: 0,
        });
    // SAFETY: polls the three descriptors with no timeout. The array outlives the call.
    while unsafe { libc::poll(streams.as_mut_ptr(), streams.len() as libc::nfds_t, 0) } < 0 {
        if std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted {
            std::process::abort();
        }
    }
    for _ in streams
        .iter()
        .filter(|stream| stream.revents & libc::POLLNVAL != 0)
    {
        // SAFETY: opens a path; the lowest free descriptor is the closed standard one.
        if unsafe { libc::open(c"/dev/null".as_ptr(), libc::O_RDWR) } < 0 {
            // No subsequent file may become stdin, stdout or stderr.
            std::process::abort();
        }
    }
}
