//! OS descriptor classification: Node node_util.cc GetUVHandleTypeCode and
//! libuv unix/tty.c uv_guess_handle. Numeric values are the native binding ABI.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Kind {
    Tcp,
    Tty,
    Udp,
    File,
    Pipe,
    Unknown,
}
#[cfg(unix)]
pub(crate) fn guess(fd: i32) -> Kind {
    if fd < 0 {
        return Kind::Unknown;
    }
    if unsafe { libc::isatty(fd) } != 0 {
        return Kind::Tty;
    }
    let Some(mode) = file_mode(fd) else {
        return Kind::Unknown;
    };
    match mode & libc::S_IFMT {
        libc::S_IFREG | libc::S_IFCHR => Kind::File,
        libc::S_IFIFO => Kind::Pipe,
        libc::S_IFSOCK => socket_kind(fd),
        _ => Kind::Unknown,
    }
}
#[cfg(unix)]
fn file_mode(fd: i32) -> Option<libc::mode_t> {
    let mut stat = std::mem::MaybeUninit::<libc::stat>::uninit();
    if unsafe { libc::fstat(fd, stat.as_mut_ptr()) } != 0 {
        return None;
    }
    Some(unsafe { stat.assume_init() }.st_mode)
}
#[cfg(unix)]
fn socket_kind(fd: i32) -> Kind {
    let mut address = std::mem::MaybeUninit::<libc::sockaddr_storage>::zeroed();
    let mut length = std::mem::size_of::<libc::sockaddr_storage>() as libc::socklen_t;
    if unsafe { libc::getsockname(fd, address.as_mut_ptr().cast(), &mut length) } != 0 {
        return Kind::Unknown;
    }
    let family = unsafe { address.assume_init() }.ss_family as i32;
    match (socket_type(fd), family) {
        (Some(libc::SOCK_DGRAM), libc::AF_INET | libc::AF_INET6) => Kind::Udp,
        (Some(libc::SOCK_STREAM), libc::AF_INET | libc::AF_INET6) => Kind::Tcp,
        (Some(libc::SOCK_STREAM), libc::AF_UNIX) => Kind::Pipe,
        _ => Kind::Unknown,
    }
}
#[cfg(unix)]
fn socket_type(fd: i32) -> Option<i32> {
    let mut kind = 0i32;
    let mut length = std::mem::size_of_val(&kind) as libc::socklen_t;
    let status = unsafe {
        libc::getsockopt(
            fd,
            libc::SOL_SOCKET,
            libc::SO_TYPE,
            (&mut kind as *mut i32).cast(),
            &mut length,
        )
    };
    (status == 0).then_some(kind)
}
#[cfg(not(unix))]
pub(crate) fn guess(_: i32) -> Kind {
    Kind::Unknown
}
