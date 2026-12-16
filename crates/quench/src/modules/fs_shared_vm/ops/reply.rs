//! Replies and host-call outcomes shared by the operations: how a result becomes a reply, or the error it fails with.

use super::*;
use crate::modules::node_errors_shared_vm::ensure;

pub(super) fn value(value: RootId) -> Result<Reply, RootedError> {
    Ok(Reply::Value(value))
}

pub(super) fn nothing(c: &mut Context<'_>) -> Result<Reply, RootedError> {
    value(c.undefined())
}

/// The outcome of a host call that returns nothing.
pub(super) fn completed(
    c: &mut Context<'_>,
    result: io::Result<()>,
    call: Syscall<'_>,
) -> Result<Reply, RootedError> {
    failure::check(c, result, call)?;
    nothing(c)
}

pub(crate) fn c_path(path: &Path) -> io::Result<CString> {
    CString::new(path.as_os_str().as_bytes())
        .map_err(|_| io::Error::from_raw_os_error(libc::EINVAL))
}

/// A libc call's status as a result.
pub(super) fn status(code: libc::c_int) -> io::Result<()> {
    if code == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Run `operation` on the descriptor `fd` from the host's descriptor table.
pub(crate) fn with_descriptor<T>(
    c: &mut Context<'_>,
    fd: i32,
    operation: impl FnOnce(&mut std::fs::File) -> io::Result<T>,
) -> io::Result<T> {
    let fs = crate::modules::js::node_state(c).borrow().fs.clone();
    fs.with_descriptor(fd, operation)
}

pub(super) fn raw_descriptor(
    c: &mut Context<'_>,
    fd: i32,
    operation: impl FnOnce(libc::c_int) -> libc::c_int,
) -> io::Result<()> {
    with_descriptor(c, fd, |file| {
        status(operation(std::os::fd::AsRawFd::as_raw_fd(file)))
    })
}

/// `getValidMode(mode, type)`: absent is `default`, else an integer within `maximum`.
pub(crate) fn valid_mode(
    c: &mut Context<'_>,
    mode: RootId,
    maximum: i32,
    default: i32,
) -> Result<i32, RootedError> {
    if is_nullish(c, mode) {
        return Ok(default);
    }
    let Some(number) = c.rooted_value(mode).and_then(|value| value.as_number()) else {
        let error = c.type_error_rooted("mode must be int32 or null/undefined")?;
        crate::modules::node_errors_shared_vm::decorate_type_error(
            c,
            error,
            crate::modules::codes::INVALID_ARG_TYPE,
        )?;
        return Err(c.throw(error));
    };
    let mode = number.trunc();
    ensure(!(0.0..=f64::from(maximum)).contains(&mode), || {
        failure::plain(
            c,
            crate::modules::codes::OUT_OF_RANGE,
            &format!("mode is out of range: >= 0 && <= {maximum}"),
            true,
        )
    })?;
    Ok(mode as i32)
}
