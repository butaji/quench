//! The error a watch that cannot start reports: its code, message and the path it watched.

use super::*;

/// The capture slot of the `filename` and `path` members: the watched path.
const FILENAME_CAPTURE: usize = 2;

pub(super) fn watch_error(
    context: &mut NativeContext<'_>,
    error: std::io::Error,
    filename: RootId,
) -> Result<RootedError, RootedError> {
    let errno = error.raw_os_error().map(|errno| -f64::from(errno));
    let code = errno
        .map(crate::modules::util_system_error_shared_vm::system_error_name)
        .unwrap_or_else(|| "UNKNOWN".to_owned());
    let message = crate::modules::fs_error_codes::strerror(&code);
    let display = context.to_string(filename)?;
    let exception = context.error_rooted(&format!("{code}: {message}, watch '{display}'"))?;
    if let Some(errno) = errno {
        let errno = context.number(errno);
        define_data(
            context,
            exception,
            &[(Key::Name("errno"), errno)],
            Attrs::ENUMERABLE,
        )?;
    }
    let syscall = context.string_rooted("watch");
    define_data(
        context,
        exception,
        &[(Key::Name("syscall"), syscall)],
        Attrs::ENUMERABLE,
    )?;
    let code = context.string_rooted(&code);
    install_watch_members(context, exception, code, filename)?;
    Ok(context.throw(exception))
}

/// The `code`, `path` and `filename` members of a watch error: its code and the watched path.
fn install_watch_members(
    context: &mut NativeContext<'_>,
    exception: RootId,
    code: RootId,
    filename: RootId,
) -> Result<(), RootedError> {
    install_members(
        context,
        exception,
        &[
            Member::Data(Key::Name("code"), DataValue::Capture(0)),
            Member::Data(Key::Name("path"), DataValue::Capture(1)),
            Member::Data(Key::Name("filename"), DataValue::Capture(FILENAME_CAPTURE)),
        ],
        Attrs::ENUMERABLE,
        &[code, filename, filename],
    )
}
