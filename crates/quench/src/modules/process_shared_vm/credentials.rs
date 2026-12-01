//! Process credentials: user and group ids, by id or by name, and the OS errors their calls raise.

use super::*;
use crate::modules::node_errors_shared_vm::{Plain, throw_plain_coded, throw_with_code};

pub(crate) fn getuid(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    #[cfg(unix)]
    let id = unsafe { libc::getuid() };
    #[cfg(not(unix))]
    let id = 0u32;
    Ok(context.number(id as f64))
}

pub(crate) fn geteuid(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    #[cfg(unix)]
    let id = unsafe { libc::geteuid() };
    #[cfg(not(unix))]
    let id = 0u32;
    Ok(context.number(id as f64))
}

pub(crate) fn getgid(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    #[cfg(unix)]
    let id = unsafe { libc::getgid() };
    #[cfg(not(unix))]
    let id = 0u32;
    Ok(context.number(id as f64))
}

pub(crate) fn getegid(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    #[cfg(unix)]
    let id = unsafe { libc::getegid() };
    #[cfg(not(unix))]
    let id = 0u32;
    Ok(context.number(id as f64))
}

#[derive(Clone, Copy)]
pub(super) enum CredentialKind {
    Uid,
    Euid,
    Gid,
    Egid,
}

pub(crate) fn setuid(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    set_credential(context, args.first().copied(), CredentialKind::Uid)
}

pub(crate) fn seteuid(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    set_credential(context, args.first().copied(), CredentialKind::Euid)
}

pub(crate) fn setgid(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    set_credential(context, args.first().copied(), CredentialKind::Gid)
}

pub(crate) fn setegid(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    set_credential(context, args.first().copied(), CredentialKind::Egid)
}

#[cfg(unix)]
pub(super) fn credential_name_exists(name: &std::ffi::CString) -> bool {
    unsafe { !libc::getpwnam(name.as_ptr()).is_null() }
}

#[cfg(not(unix))]
pub(super) fn credential_name_exists(_: &std::ffi::CString) -> bool {
    false
}

#[cfg(unix)]
pub(super) fn credential_name_by_uid(uid: u32) -> Option<std::ffi::CString> {
    let entry = unsafe { libc::getpwuid(uid as libc::uid_t) };
    (!entry.is_null()).then(|| unsafe { std::ffi::CStr::from_ptr((*entry).pw_name) }.to_owned())
}

#[cfg(not(unix))]
pub(super) fn credential_name_by_uid(_: u32) -> Option<std::ffi::CString> {
    None
}

pub(super) fn throw_os_process_error(
    context: &mut NativeContext<'_>,
    syscall: &str,
    error: std::io::Error,
) -> Result<RootedError, RootedError> {
    let errno = error.raw_os_error().unwrap_or(libc::EINVAL);
    let error = errno_exception(context, errno, syscall, None)?;
    Ok(context.throw(error))
}

/// Node's C++ `ErrnoException`: `"<code>, <strerror>"`, then ` '<path>'` when a path is
/// given, with `errno` (positive), `code`, `path` and `syscall` set in that order.
pub(crate) fn errno_exception(
    context: &mut NativeContext<'_>,
    errno: i32,
    syscall: &str,
    path: Option<&str>,
) -> Result<RootId, RootedError> {
    let code = super::super::util_system_error_shared_vm::system_error_code(-f64::from(errno))
        .unwrap_or("UNKNOWN");
    // libc's message is copied before any other host operation can overwrite it.
    let description = unsafe {
        std::ffi::CStr::from_ptr(libc::strerror(errno))
            .to_string_lossy()
            .into_owned()
    };
    let message = match path {
        Some(path) => format!("{code}, {description} '{path}'"),
        None => format!("{code}, {description}"),
    };
    let error = context.error_rooted(&message)?;
    let errno = context.number(f64::from(errno));
    install(context, error, "errno", errno)?;
    set_text(context, error, "code", code)?;
    if let Some(path) = path {
        set_text(context, error, "path", path)?;
    }
    set_text(context, error, "syscall", syscall)?;
    Ok(error)
}

pub(super) fn unknown_credential(
    context: &mut NativeContext<'_>,
    kind: &str,
    name: &str,
) -> Result<RootedError, RootedError> {
    throw_process_error(
        context,
        &format!("{kind} identifier does not exist: {name}"),
        crate::modules::codes::UNKNOWN_CREDENTIAL,
        false,
    )
}

fn set_credential(
    context: &mut NativeContext<'_>,
    value: Option<RootId>,
    kind: CredentialKind,
) -> Result<RootId, RootedError> {
    let Some(value) = value else {
        return Err(credential_type_error(context, None)?);
    };
    let id = parse_credential_id(context, value, kind)?;
    apply_credential(context, id, kind)
}

fn parse_credential_id(
    context: &mut NativeContext<'_>,
    value: RootId,
    kind: CredentialKind,
) -> Result<u32, RootedError> {
    let rooted = context
        .rooted_value(value)
        .ok_or_else(|| RootedError::host("invalid process credential argument"))?;
    if let Some(number) = rooted.as_number() {
        if !number.is_finite() || number.fract() != 0.0 || number < 0.0 || number > u32::MAX as f64
        {
            let error = context.range_error_rooted(&format!(
                "The value of \"id\" is out of range. It must be >= 0 and <= {}. Received {number}",
                u32::MAX
            ))?;
            return Err(throw_with_code(
                context,
                error,
                crate::modules::codes::OUT_OF_RANGE,
            ));
        }
        Ok(number as u32)
    } else if let Some(name) = context.string_text(value)? {
        let Some(id) = credential_id_by_name(&name, kind) else {
            let noun = match kind {
                CredentialKind::Uid | CredentialKind::Euid => "User",
                CredentialKind::Gid | CredentialKind::Egid => "Group",
            };
            return Err(throw_process_error(
                context,
                &format!("{noun} identifier does not exist: {name}"),
                crate::modules::codes::UNKNOWN_CREDENTIAL,
                false,
            )?);
        };
        Ok(id)
    } else {
        Err(credential_type_error(context, Some(value))?)
    }
}

fn apply_credential(
    context: &mut NativeContext<'_>,
    id: u32,
    kind: CredentialKind,
) -> Result<RootId, RootedError> {
    let errno = credential_syscall(id, kind);
    if errno == 0 {
        return Ok(context.undefined());
    }
    let code = errno_name(errno);
    let message = unsafe {
        std::ffi::CStr::from_ptr(libc::strerror(errno))
            .to_string_lossy()
            .into_owned()
    };
    Err(throw_process_error(
        context,
        &format!("{code}, {message}"),
        code,
        false,
    )?)
}

fn credential_syscall(id: u32, kind: CredentialKind) -> i32 {
    #[cfg(unix)]
    {
        let result = unsafe {
            match kind {
                CredentialKind::Uid => libc::setuid(id),
                CredentialKind::Euid => libc::seteuid(id),
                CredentialKind::Gid => libc::setgid(id),
                CredentialKind::Egid => libc::setegid(id),
            }
        };
        if result == 0 {
            0
        } else {
            std::io::Error::last_os_error()
                .raw_os_error()
                .unwrap_or(libc::EINVAL)
        }
    }
    #[cfg(not(unix))]
    {
        let _ = (id, kind);
        libc::ENOSYS
    }
}

pub(super) fn credential_id_by_name(name: &str, kind: CredentialKind) -> Option<u32> {
    #[cfg(unix)]
    {
        let name = std::ffi::CString::new(name).ok()?;
        unsafe {
            match kind {
                CredentialKind::Uid | CredentialKind::Euid => libc::getpwnam(name.as_ptr())
                    .as_ref()
                    .map(|entry| entry.pw_uid),
                CredentialKind::Gid | CredentialKind::Egid => libc::getgrnam(name.as_ptr())
                    .as_ref()
                    .map(|entry| entry.gr_gid),
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _ = (name, kind);
        None
    }
}

pub(super) fn credential_type_error(
    context: &mut NativeContext<'_>,
    value: Option<RootId>,
) -> Result<RootedError, RootedError> {
    let received = match value {
        None => "undefined".to_owned(),
        Some(value) => received_type(context, value)?,
    };
    throw_process_error(
        context,
        &format!("The \"id\" argument must be one of type number or string. Received {received}"),
        crate::modules::codes::INVALID_ARG_TYPE,
        true,
    )
}

pub(super) fn throw_process_error(
    context: &mut NativeContext<'_>,
    message: &str,
    code: &str,
    type_error: bool,
) -> Result<RootedError, RootedError> {
    Ok(throw_plain_coded(
        context,
        if type_error {
            Plain::TypeError
        } else {
            Plain::Error
        },
        code,
        message,
    ))
}

fn errno_name(errno: i32) -> &'static str {
    match errno {
        libc::EPERM => "EPERM",
        libc::EACCES => "EACCES",
        libc::ENOENT => "ENOENT",
        libc::EIO => "EIO",
        libc::EBADF => "EBADF",
        libc::EAGAIN => "EAGAIN",
        libc::ENOMEM => "ENOMEM",
        libc::EFAULT => "EFAULT",
        libc::ENOTDIR => "ENOTDIR",
        libc::ELOOP => "ELOOP",
        libc::ETXTBSY => "ETXTBSY",
        libc::E2BIG => "E2BIG",
        libc::EINVAL => "EINVAL",
        libc::ENOSYS => "ENOSYS",
        _ => "UNKNOWN",
    }
}
