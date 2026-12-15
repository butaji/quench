//! The `os.constants` tables: the `dlopen` flags, the errno inventory, the signal names and the
//! scheduling priorities.
use super::*;
use crate::modules::event_target_shared_vm::{install_members, Attrs, DataValue, Key, Member};

/// Node's OS constant inventory differs from libuv's error-name inventory; these are the errno
/// names Node exposes in `os.constants.errno`.
const ERRNO_CONSTANTS: &[(&str, libc::c_int)] = &[
    ("E2BIG", libc::E2BIG),
    ("EACCES", libc::EACCES),
    ("EADDRINUSE", libc::EADDRINUSE),
    ("EADDRNOTAVAIL", libc::EADDRNOTAVAIL),
    ("EAFNOSUPPORT", libc::EAFNOSUPPORT),
    ("EAGAIN", libc::EAGAIN),
    ("EALREADY", libc::EALREADY),
    ("EBADF", libc::EBADF),
    ("EBADMSG", libc::EBADMSG),
    ("EBUSY", libc::EBUSY),
    ("ECANCELED", libc::ECANCELED),
    ("ECHILD", libc::ECHILD),
    ("ECONNABORTED", libc::ECONNABORTED),
    ("ECONNREFUSED", libc::ECONNREFUSED),
    ("ECONNRESET", libc::ECONNRESET),
    ("EDEADLK", libc::EDEADLK),
    ("EDESTADDRREQ", libc::EDESTADDRREQ),
    ("EDOM", libc::EDOM),
    ("EDQUOT", libc::EDQUOT),
    ("EEXIST", libc::EEXIST),
    ("EFAULT", libc::EFAULT),
    ("EFBIG", libc::EFBIG),
    ("EHOSTUNREACH", libc::EHOSTUNREACH),
    ("EIDRM", libc::EIDRM),
    ("EILSEQ", libc::EILSEQ),
    ("EINPROGRESS", libc::EINPROGRESS),
    ("EINTR", libc::EINTR),
    ("EINVAL", libc::EINVAL),
    ("EIO", libc::EIO),
    ("EISCONN", libc::EISCONN),
    ("EISDIR", libc::EISDIR),
    ("ELOOP", libc::ELOOP),
    ("EMFILE", libc::EMFILE),
    ("EMLINK", libc::EMLINK),
    ("EMSGSIZE", libc::EMSGSIZE),
    ("EMULTIHOP", libc::EMULTIHOP),
    ("ENAMETOOLONG", libc::ENAMETOOLONG),
    ("ENETDOWN", libc::ENETDOWN),
    ("ENETRESET", libc::ENETRESET),
    ("ENETUNREACH", libc::ENETUNREACH),
    ("ENFILE", libc::ENFILE),
    ("ENOBUFS", libc::ENOBUFS),
    ("ENODATA", libc::ENODATA),
    ("ENODEV", libc::ENODEV),
    ("ENOENT", libc::ENOENT),
    ("ENOEXEC", libc::ENOEXEC),
    ("ENOLCK", libc::ENOLCK),
    ("ENOLINK", libc::ENOLINK),
    ("ENOMEM", libc::ENOMEM),
    ("ENOMSG", libc::ENOMSG),
    ("ENOPROTOOPT", libc::ENOPROTOOPT),
    ("ENOSPC", libc::ENOSPC),
    ("ENOSR", libc::ENOSR),
    ("ENOSTR", libc::ENOSTR),
    ("ENOSYS", libc::ENOSYS),
    ("ENOTCONN", libc::ENOTCONN),
    ("ENOTDIR", libc::ENOTDIR),
    ("ENOTEMPTY", libc::ENOTEMPTY),
    ("ENOTSOCK", libc::ENOTSOCK),
    ("ENOTSUP", libc::ENOTSUP),
    ("ENOTTY", libc::ENOTTY),
    ("ENXIO", libc::ENXIO),
    ("EOPNOTSUPP", libc::EOPNOTSUPP),
    ("EOVERFLOW", libc::EOVERFLOW),
    ("EPERM", libc::EPERM),
    ("EPIPE", libc::EPIPE),
    ("EPROTO", libc::EPROTO),
    ("EPROTONOSUPPORT", libc::EPROTONOSUPPORT),
    ("EPROTOTYPE", libc::EPROTOTYPE),
    ("ERANGE", libc::ERANGE),
    ("EROFS", libc::EROFS),
    ("ESPIPE", libc::ESPIPE),
    ("ESRCH", libc::ESRCH),
    ("ESTALE", libc::ESTALE),
    ("ETIME", libc::ETIME),
    ("ETIMEDOUT", libc::ETIMEDOUT),
    ("ETXTBSY", libc::ETXTBSY),
    ("EWOULDBLOCK", libc::EWOULDBLOCK),
    ("EXDEV", libc::EXDEV),
];

pub(super) fn build_constants(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let result = c.null_object_rooted()?;
    number(
        c,
        result,
        "UV_UDP_REUSEADDR",
        f64::from(super::super::util_system_error_shared_vm::UV_UDP_REUSEADDR),
    )?;
    let dlopen = dlopen_constants(c)?;
    install_members(
        c,
        result,
        &[Member::Data(Key::Name("dlopen"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[dlopen],
    )?;
    let errno = c.null_object_rooted()?;
    for &(name, value) in ERRNO_CONSTANTS {
        number(c, errno, name, f64::from(value))?;
    }
    install_members(
        c,
        result,
        &[Member::Data(Key::Name("errno"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[errno],
    )?;
    let signals = super::super::os_shared_vm::signal_constants(
        c,
        super::super::process_signals_state::SIGNALS,
    )?;
    install_members(
        c,
        result,
        &[Member::Data(Key::Name("signals"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[signals],
    )?;
    let priority = priority_constants(c)?;
    install_members(
        c,
        result,
        &[Member::Data(Key::Name("priority"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[priority],
    )?;
    Ok(result)
}

fn dlopen_constants(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let dlopen = c.null_object_rooted()?;
    for (name, value) in [
        ("RTLD_LAZY", libc::RTLD_LAZY),
        ("RTLD_NOW", libc::RTLD_NOW),
        ("RTLD_GLOBAL", libc::RTLD_GLOBAL),
        ("RTLD_LOCAL", libc::RTLD_LOCAL),
        // glibc's deep binding flag has no Darwin equivalent.
        #[cfg(target_os = "linux")]
        ("RTLD_DEEPBIND", libc::RTLD_DEEPBIND),
    ] {
        number(c, dlopen, name, f64::from(value))?;
    }
    Ok(dlopen)
}

fn priority_constants(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let priority = c.null_object_rooted()?;
    const PRIORITIES: &[(&str, i32)] = &[
        ("PRIORITY_LOW", 19),
        ("PRIORITY_BELOW_NORMAL", 10),
        ("PRIORITY_NORMAL", 0),
        ("PRIORITY_ABOVE_NORMAL", -7),
        ("PRIORITY_HIGH", -14),
        ("PRIORITY_HIGHEST", -20),
    ];
    for &(name, value) in PRIORITIES {
        number(c, priority, name, f64::from(value))?;
    }
    Ok(priority)
}
