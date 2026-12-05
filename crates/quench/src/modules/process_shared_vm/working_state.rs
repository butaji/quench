//! Working state: `process.cwd`, `chdir`, `umask` and `hrtime`.

use super::*;
use crate::modules::js::node_state;
use crate::modules::node_errors_shared_vm::{
    Plain, plain_coded, throw_plain_coded, throw_with_code,
};

pub(crate) fn cwd(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::host::startup_snapshot::refuse_process_state(context, "process.cwd()")?;
    let cwd = node_state(context).borrow().cwd.clone();
    match cwd.query_path() {
        Ok(path) => Ok(context.string_rooted(&path.to_string_lossy())),
        Err(error) => {
            let (code, errno) = super::super::fs_error_codes::code_for(&error);
            let message = if code == "ENOENT" {
                "ENOENT: process.cwd failed with error no such file or directory, the current working directory was likely removed without changing the working directory, uv_cwd".to_owned()
            } else {
                format!(
                    "{code}: {}, uv_cwd",
                    super::super::fs_error_codes::strerror(code)
                )
            };
            let error = plain_coded(context, Plain::Error, code, &message)?;
            set_text(context, error, "syscall", "uv_cwd")?;
            let errno = context.number(errno as f64);
            install(context, error, "errno", errno)?;
            Err(context.throw(error))
        }
    }
}

const NANOSECONDS_PER_SECOND: f64 = quench_runtime::units::NANOSECONDS_PER_SECOND as f64;

/// The monotonic clock `process.hrtime` reads, in nanoseconds.
fn monotonic_ns(context: &mut NativeContext<'_>) -> Result<f64, RootedError> {
    let control = node_state(context).borrow().process_control.clone();
    control
        .monotonic_now_ns()
        .or_else(|| {
            control
                .performance_origins()
                .map(|(origin, _)| origin + control.uptime() * NANOSECONDS_PER_SECOND)
        })
        .ok_or_else(|| RootedError::host("Monotonic clock is unavailable"))
}

/// `process.hrtime([time])`: `[seconds, nanoseconds]` now, or since `time`.
pub(crate) fn hrtime(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let now = monotonic_ns(context)?;
    let mut seconds = (now / NANOSECONDS_PER_SECOND).floor();
    let mut nanoseconds = now.rem_euclid(NANOSECONDS_PER_SECOND);
    let previous = args.first().copied().filter(|root| {
        context
            .rooted_value(*root)
            .is_some_and(|value| !value.is_undefined())
    });
    if let Some(previous) = previous {
        require_hrtime_tuple(context, previous)?;
        let previous_seconds = hrtime_tuple_part(context, previous, "0")?;
        let previous_nanoseconds = hrtime_tuple_part(context, previous, "1")?;
        seconds -= previous_seconds;
        nanoseconds -= previous_nanoseconds;
        if nanoseconds < 0.0 {
            seconds -= 1.0;
            nanoseconds += NANOSECONDS_PER_SECOND;
        }
    }
    let seconds = context.number(seconds);
    let nanoseconds = context.number(nanoseconds);
    context.array_rooted(&[seconds, nanoseconds])
}

/// The `time` argument of `hrtime` must be an Array of exactly two entries.
fn require_hrtime_tuple(
    context: &mut NativeContext<'_>,
    previous: RootId,
) -> Result<(), RootedError> {
    if !context.is_array_rooted(previous)? {
        return Err(
            super::super::util_shared_vm::argument_type_error_with_expected(
                context,
                previous,
                "time",
                "an instance of Array",
            )?,
        );
    }
    let length_key = context.string_rooted("length");
    let length = context.get_property_rooted(previous, length_key)?;
    let length = context
        .rooted_value(length)
        .and_then(|value| value.as_number())
        .unwrap_or(f64::NAN);
    const HRTIME_TUPLE: f64 = 2.0;
    if length != HRTIME_TUPLE {
        let error = context.range_error_rooted(&format!(
            "The value of \"time\" is out of range. It must be 2. Received {length}"
        ))?;
        return Err(throw_with_code(
            context,
            error,
            crate::modules::codes::OUT_OF_RANGE,
        ));
    }
    Ok(())
}

/// One numeric entry of a `hrtime` tuple; a non-number reads as NaN.
fn hrtime_tuple_part(
    context: &mut NativeContext<'_>,
    previous: RootId,
    index: &str,
) -> Result<f64, RootedError> {
    let key = context.string_rooted(index);
    let value = context.get_property_rooted(previous, key)?;
    Ok(context
        .rooted_value(value)
        .and_then(|value| value.as_number())
        .unwrap_or(f64::NAN))
}

/// `process.hrtime.bigint()`: the monotonic clock in nanoseconds, as a BigInt.
pub(crate) fn hrtime_bigint(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let now = monotonic_ns(context)?;
    Ok(context.bigint_rooted(now as i128))
}

pub(crate) fn chdir(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let Some(directory) = args.first().copied() else {
        return Err(chdir_type_error(context)?);
    };
    if context.is_object_rooted(directory)? {
        return Err(chdir_type_error(context)?);
    }
    let Some(directory) = context.string_text(directory)? else {
        return Err(chdir_type_error(context)?);
    };
    let cwd = node_state(context).borrow().cwd.clone();
    match process_state::change_directory_cwd(&cwd, &directory) {
        Ok(()) => Ok(context.undefined()),
        Err(error) => {
            let exception = plain_coded(context, Plain::Error, error.code, &error.message)?;
            set_text(context, exception, "syscall", "chdir")?;
            set_text(context, exception, "path", &error.path)?;
            set_text(context, exception, "dest", &error.destination)?;
            let errno = context.number(error.errno as f64);
            install(context, exception, "errno", errno)?;
            Err(context.throw(exception))
        }
    }
}

fn chdir_type_error(context: &mut NativeContext<'_>) -> Result<RootedError, RootedError> {
    Ok(throw_plain_coded(
        context,
        Plain::TypeError,
        crate::modules::codes::INVALID_ARG_TYPE,
        "The \"directory\" argument must be of type string",
    ))
}

/// The process binding's raw `umask(mask)`: an explicit undefined mask reads it, as none does.
pub(crate) fn raw_umask(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let read = args.first().is_none_or(|mask| {
        context
            .rooted_value(*mask)
            .is_some_and(|value| value.is_undefined())
    });
    umask(context, receiver, if read { &[] } else { args })
}

pub(crate) fn umask(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let Some(mask) = args.first().copied() else {
        let current = node_state(context).borrow().process_control.umask();
        return Ok(context.number(current as f64));
    };
    let Some(parsed) = parse_umask_mask(context, mask)? else {
        return Err(throw_plain_coded(
            context,
            Plain::TypeError,
            crate::modules::codes::INVALID_ARG_TYPE,
            "The \"mask\" argument must be of type number or string",
        ));
    };
    let previous = node_state(context)
        .borrow()
        .process_control
        .update_umask(parsed);
    Ok(context.number(previous as f64))
}

/// A `umask` mask: a non-negative integral number, or an octal string. `None` for any
/// other value; an unparsable string is a RangeError.
fn parse_umask_mask(
    context: &mut NativeContext<'_>,
    mask: RootId,
) -> Result<Option<u32>, RootedError> {
    let value = context
        .rooted_value(mask)
        .ok_or_else(|| RootedError::host("invalid process.umask argument root"))?;
    if let Some(number) = value.as_number() {
        return Ok(
            (number.is_finite() && number >= 0.0 && number.fract() == 0.0).then_some(number as u32),
        );
    }
    let Some(text) = context.string_text(mask)? else {
        return Ok(None);
    };
    match u32::from_str_radix(&text, quench_runtime::units::OCTAL_RADIX) {
        Ok(parsed) => Ok(Some(parsed)),
        Err(_) => {
            let error = context.type_error_rooted(&format!(
                "The \"mask\" argument is invalid. Received {text}"
            ))?;
            Err(throw_with_code(
                context,
                error,
                crate::modules::codes::INVALID_ARG_VALUE,
            ))
        }
    }
}

#[cfg(not(target_os = "linux"))]
fn integer_argument(
    context: &mut NativeContext<'_>,
    value: Option<RootId>,
    name: &str,
) -> Result<i32, RootedError> {
    let Some(value) = value else {
        return Err(RootedError::host(format!("missing process.kill {name}")));
    };
    if let Some(number) = context
        .rooted_value(value)
        .and_then(|value| value.as_number())
    {
        return Ok(number as i32);
    }
    if let Some(text) = context.string_text(value)? {
        if let Ok(number) = text.parse::<i32>() {
            return Ok(number);
        }
    }
    Err(RootedError::host(format!("invalid process.kill {name}")))
}
