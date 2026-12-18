//! `util` system errors: `getSystemError*`, `_errnoException` and `_exceptionWithHostPort`.

use super::*;

pub(crate) fn get_system_error_name(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let number = system_error_number(c, args)?;
    Ok(c.string_rooted(&crate::modules::util_system_error_shared_vm::system_error_name(number)))
}

pub(crate) fn get_system_error_message(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let number = system_error_number(c, args)?;
    let number = c.number(number);
    crate::modules::util_system_error_shared_vm::error_message(c, this, &[number])
}

pub(crate) fn get_system_error_map(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::util_system_error_shared_vm::error_map(c, this, args)
}

/// `validateNumber(err, 'err')` and `err < 0 && isSafeInteger(err)`.
fn system_error_number(c: &mut Context<'_>, args: &[RootId]) -> Result<f64, RootedError> {
    let value = arg(c, args, 0);
    let Some(number) = c.rooted_value(value).and_then(|value| value.as_number()) else {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            c, value, "err", "number",
        )?);
    };
    if number >= 0.0
        || number.fract() != 0.0
        || number < -crate::modules::util_shared_vm::MAX_SAFE_INTEGER
    {
        let received = crate::modules::util_shared_vm::range_error_received(c, value)?;
        let error = c.range_error_rooted(&format!(
            "The value of \"err\" is out of range. It must be a negative integer. Received {received}"
        ))?;
        crate::modules::node_errors_shared_vm::decorate_range_error(
            c,
            error,
            crate::modules::codes::OUT_OF_RANGE,
        )?;
        return Err(c.throw(error));
    }
    Ok(number)
}

/// The `original` argument of `util._errnoException(err, syscall, original)`.
const ERRNO_ORIGINAL_ARG: usize = 2;
/// The `address`, `port` and `additional` arguments of `util._exceptionWithHostPort`.
const HOST_PORT_ADDRESS_ARG: usize = 2;
const HOST_PORT_PORT_ARG: usize = 3;
const HOST_PORT_ADDITIONAL_ARG: usize = 4;

/// `util._errnoException(err, syscall, original)`.
pub(crate) fn errno_exception(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let errno = arg(c, args, 0);
    let syscall = arg(c, args, 1);
    let original = arg(c, args, ERRNO_ORIGINAL_ARG);
    let code = crate::modules::util_system_error_shared_vm::system_error_name(c.to_number(errno)?);
    let syscall_text = c.to_string(syscall)?;
    let message = if c.truthy_rooted(original)? {
        format!("{syscall_text} {code} {}", c.to_string(original)?)
    } else {
        format!("{syscall_text} {code}")
    };
    let error = c.error_rooted(&message)?;
    let code = c.string_rooted(&code);
    for (name, value) in [("errno", errno), ("code", code), ("syscall", syscall)] {
        c.assign_named_property_rooted(error, name, value)?;
    }
    Ok(error)
}

/// `util._exceptionWithHostPort(err, syscall, address, port, additional)`.
pub(crate) fn exception_with_host_port(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let errno = arg(c, args, 0);
    let syscall = arg(c, args, 1);
    let address = arg(c, args, HOST_PORT_ADDRESS_ARG);
    let port = arg(c, args, HOST_PORT_PORT_ARG);
    let additional = arg(c, args, HOST_PORT_ADDITIONAL_ARG);
    let code = crate::modules::util_system_error_shared_vm::system_error_name(c.to_number(errno)?);
    let mut details = String::new();
    let has_port = c.truthy_rooted(port)? && number_positive(c, port);
    if has_port {
        details = format!("{}:{}", c.to_string(address)?, c.to_string(port)?);
    } else if c.truthy_rooted(address)? {
        details = c.to_string(address)?;
    }
    if c.truthy_rooted(additional)? {
        details.push_str(&format!(" - Local ({})", c.to_string(additional)?));
    }
    let syscall_text = c.to_string(syscall)?;
    let error = c.error_rooted(&format!("{syscall_text} {code} {details}"))?;
    let code = c.string_rooted(&code);
    for (name, value) in [
        ("errno", errno),
        ("code", code),
        ("syscall", syscall),
        ("address", address),
    ] {
        c.assign_named_property_rooted(error, name, value)?;
    }
    if has_port {
        c.assign_named_property_rooted(error, quench_runtime::static_name!("port"), port)?;
    }
    Ok(error)
}

fn number_positive(c: &Context<'_>, value: RootId) -> bool {
    c.rooted_value(value)
        .and_then(|value| value.as_number())
        .is_none_or(|number| number > 0.0)
}
