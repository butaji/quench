//! Supplementary groups: `process.getgroups`, `setgroups` and `initgroups`.

use super::*;
use crate::modules::node_errors_shared_vm::ensure;
use crate::modules::node_errors_shared_vm::throw_with_code;

pub(crate) fn setgroups(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let Some(groups) = args.first().copied() else {
        return Err(groups_type_error(context, None)?);
    };
    ensure(!is_array(context, groups)?, || {
        groups_type_error(context, Some(groups))?
    })?;
    let length_key = context.string_rooted("length");
    let length = context.get_property_rooted(groups, length_key)?;
    let length = context
        .rooted_value(length)
        .and_then(Value::as_number)
        .unwrap_or_default() as usize;
    let mut group_ids = Vec::with_capacity(length);
    for index in 0..length {
        let key = context.string_rooted(&index.to_string());
        let value = context.get_property_rooted(groups, key)?;
        group_ids.push(parse_group_id(context, value, Some(index))?);
    }
    apply_groups(context, &group_ids)
}

pub(crate) fn initgroups(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let Some(user) = args.first().copied() else {
        return Err(user_argument_type_error(context, None)?);
    };
    let user_value = context
        .rooted_value(user)
        .ok_or_else(|| RootedError::host("invalid process initgroups user root"))?;
    if user_value.as_number().is_none() && context.string_text(user)?.is_none() {
        return Err(user_argument_type_error(context, Some(user))?);
    }
    let Some(extra_group) = args.get(1).copied() else {
        return Err(extra_group_type_error(context, None)?);
    };
    let group_id = parse_group_id(context, extra_group, None)?;
    let user_name = credential_user_name(context, user)?;
    if let Err(error) = initgroups_syscall(&user_name, group_id) {
        return Err(throw_os_process_error(context, "initgroups", error)?);
    }
    Ok(context.undefined())
}

pub(super) fn is_array(
    context: &mut NativeContext<'_>,
    value: RootId,
) -> Result<bool, RootedError> {
    let global = context.global_root()?;
    let array_key = context.string_rooted("Array");
    let array = context.get_property_rooted(global, array_key)?;
    let is_array_key = context.string_rooted("isArray");
    let is_array = context.get_property_rooted(array, is_array_key)?;
    let result = context.call_rooted(is_array, array, &[value])?;
    Ok(context
        .rooted_value(result)
        .and_then(Value::as_bool)
        .unwrap_or(false))
}

fn parse_group_id(
    context: &mut NativeContext<'_>,
    value: RootId,
    index: Option<usize>,
) -> Result<u32, RootedError> {
    let rooted = context
        .rooted_value(value)
        .ok_or_else(|| RootedError::host("invalid process group argument"))?;
    let label = index.map_or_else(|| "extraGroup".to_owned(), |i| format!("groups[{i}]"));
    if let Some(number) = rooted.as_number() {
        if !number.is_finite() || number.fract() != 0.0 || number < 0.0 || number > u32::MAX as f64
        {
            let error = context.range_error_rooted(&format!(
                "The value of \"{label}\" is out of range. It must be >= 0 and <= {}. Received {number}",
                u32::MAX
            ))?;
            return Err(throw_with_code(
                context,
                error,
                crate::modules::codes::OUT_OF_RANGE.as_str(),
            ));
        }
        return Ok(number as u32);
    }
    if let Some(name) = context.string_text(value)? {
        return match credential_id_by_name(&name, CredentialKind::Gid) {
            Some(id) => Ok(id),
            None => Err(unknown_credential(context, "Group", &name)?),
        };
    }
    Err(group_argument_type_error(context, value, index)?)
}

fn credential_user_name(
    context: &mut NativeContext<'_>,
    user: RootId,
) -> Result<std::ffi::CString, RootedError> {
    let rooted = context
        .rooted_value(user)
        .ok_or_else(|| RootedError::host("invalid process initgroups user root"))?;
    let name = if let Some(name) = context.string_text(user)? {
        let c_name = std::ffi::CString::new(name.as_str()).ok();
        let exists = c_name.as_ref().is_some_and(credential_name_exists);
        if exists {
            c_name
        } else {
            return Err(unknown_credential(context, "User", &name)?);
        }
    } else if let Some(number) = rooted.as_number() {
        if !number.is_finite() || number.fract() != 0.0 || number < 0.0 || number > u32::MAX as f64
        {
            let error = context.range_error_rooted(&format!(
                "The value of \"user\" is out of range. It must be >= 0 and <= {}. Received {number}",
                u32::MAX
            ))?;
            return Err(throw_with_code(
                context,
                error,
                crate::modules::codes::OUT_OF_RANGE.as_str(),
            ));
        }
        let Some(name) = credential_name_by_uid(number as u32) else {
            return Err(unknown_credential(context, "User", &number.to_string())?);
        };
        Some(name)
    } else {
        return Err(credential_type_error(context, Some(user))?);
    };
    name.ok_or_else(|| RootedError::host("invalid process initgroups user name"))
}

fn apply_groups(context: &mut NativeContext<'_>, groups: &[u32]) -> Result<RootId, RootedError> {
    if let Err(error) = setgroups_syscall(groups) {
        return Err(throw_os_process_error(context, "setgroups", error)?);
    }
    Ok(context.undefined())
}

#[cfg(unix)]
fn initgroups_syscall(user: &std::ffi::CString, group: u32) -> std::io::Result<()> {
    #[allow(
        clippy::useless_conversion,
        reason = "initgroups takes gid_t on Linux but c_int on Apple platforms"
    )]
    let group = group
        .try_into()
        .map_err(|_| std::io::Error::from_raw_os_error(libc::EINVAL))?;
    let result = unsafe { libc::initgroups(user.as_ptr(), group) };
    if result == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

#[cfg(not(unix))]
fn initgroups_syscall(_: &std::ffi::CString, _: u32) -> std::io::Result<()> {
    Err(std::io::Error::from_raw_os_error(libc::ENOSYS))
}

#[cfg(unix)]
fn setgroups_syscall(groups: &[u32]) -> std::io::Result<()> {
    let groups = groups
        .iter()
        .copied()
        .map(|group| {
            libc::gid_t::try_from(group)
                .map_err(|_| std::io::Error::from_raw_os_error(libc::EINVAL))
        })
        .collect::<std::io::Result<Vec<_>>>()?;
    #[allow(
        clippy::useless_conversion,
        reason = "setgroups takes size_t on Linux but c_int on BSD and Apple platforms"
    )]
    let count = groups
        .len()
        .try_into()
        .map_err(|_| std::io::Error::from_raw_os_error(libc::EINVAL))?;
    let result = unsafe { libc::setgroups(count, groups.as_ptr()) };
    if result == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

#[cfg(not(unix))]
fn setgroups_syscall(_: &[u32]) -> std::io::Result<()> {
    Err(std::io::Error::from_raw_os_error(libc::ENOSYS))
}

fn groups_type_error(
    context: &mut NativeContext<'_>,
    value: Option<RootId>,
) -> Result<RootedError, RootedError> {
    let received = value.map_or_else(
        || Ok("undefined".to_owned()),
        |value| received_type(context, value),
    )?;
    throw_process_error(
        context,
        &format!("The \"groups\" argument must be an instance of Array. Received {received}"),
        crate::modules::codes::INVALID_ARG_TYPE,
        true,
    )
}

fn user_argument_type_error(
    context: &mut NativeContext<'_>,
    value: Option<RootId>,
) -> Result<RootedError, RootedError> {
    let received = value.map_or_else(
        || Ok("undefined".to_owned()),
        |value| received_type(context, value),
    )?;
    throw_process_error(
        context,
        &format!("The \"user\" argument must be one of type number or string. Received {received}"),
        crate::modules::codes::INVALID_ARG_TYPE,
        true,
    )
}

fn extra_group_type_error(
    context: &mut NativeContext<'_>,
    value: Option<RootId>,
) -> Result<RootedError, RootedError> {
    let received = value.map_or_else(
        || Ok("undefined".to_owned()),
        |value| received_type(context, value),
    )?;
    throw_process_error(
        context,
        &format!(
            "The \"extraGroup\" argument must be one of type number or string. Received {received}"
        ),
        crate::modules::codes::INVALID_ARG_TYPE,
        true,
    )
}

fn group_argument_type_error(
    context: &mut NativeContext<'_>,
    value: RootId,
    index: Option<usize>,
) -> Result<RootedError, RootedError> {
    let received = received_type(context, value)?;
    let label = index.map_or_else(|| "extraGroup".to_owned(), |i| format!("groups[{i}]"));
    throw_process_error(
        context,
        &format!(
            "The \"{label}\" argument must be one of type number or string. Received {received}"
        ),
        crate::modules::codes::INVALID_ARG_TYPE,
        true,
    )
}

pub(crate) fn getgroups(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    #[cfg(unix)]
    {
        match supplementary_groups() {
            Ok(groups) => {
                let values = groups
                    .into_iter()
                    .map(|group| context.number(f64::from(group)))
                    .collect::<Vec<_>>();
                context.array_rooted(&values)
            }
            Err(error) => getgroups_failure(context, error),
        }
    }
    #[cfg(not(unix))]
    context.array_rooted(&[])
}

/// The process's supplementary groups, with its effective group added when absent.
#[cfg(unix)]
fn supplementary_groups() -> Result<Vec<libc::gid_t>, std::io::Error> {
    let count = unsafe { libc::getgroups(0, std::ptr::null_mut()) };
    if count < 0 {
        return Err(std::io::Error::last_os_error());
    }
    let mut groups = vec![0 as libc::gid_t; count as usize];
    let count = unsafe { libc::getgroups(count, groups.as_mut_ptr()) };
    if count < 0 {
        return Err(std::io::Error::last_os_error());
    }
    groups.truncate(count as usize);
    let effective = unsafe { libc::getegid() };
    if !groups.contains(&effective) {
        groups.push(effective);
    }
    Ok(groups)
}

/// The `getgroups` system error, installed on the thrown error with its errno and code.
#[cfg(unix)]
fn getgroups_failure(
    context: &mut NativeContext<'_>,
    error: std::io::Error,
) -> Result<RootId, RootedError> {
    let errno = error.raw_os_error().unwrap_or(libc::EIO);
    let code = super::super::util_system_error_shared_vm::system_error_name(-f64::from(errno));
    let error = context.error_rooted(&format!("getgroups {code}"))?;
    let number = context.number(-f64::from(errno));
    install(context, error, "errno", number)?;
    let code = context.string_rooted(&code);
    install(context, error, "code", code)?;
    let syscall = context.string_rooted("getgroups");
    install(context, error, "syscall", syscall)?;
    Err(context.throw(error))
}
