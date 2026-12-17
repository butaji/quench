//! Path operations over their argument strings: `toNamespacedPath`, `parse`, `matchesGlob`,
//! POSIX `resolve`, and the string algorithms (`join`, `relative`, `basename`, `dirname`,
//! `extname`, `normalize`).
use super::process::{drive_cwd, process_cwd};
use super::*;
use crate::modules::path_algorithms as algo;

pub(super) fn to_namespaced_path(
    context: &mut NativeContext<'_>,
    args: &[RootId],
    flavor: Flavor,
) -> Result<RootId, RootedError> {
    let Some(argument) = args.first().copied() else {
        return Ok(context.undefined());
    };
    let Some(path) = context.string_text(argument)? else {
        return Ok(argument);
    };
    if path.is_empty() || matches!(flavor, Flavor::Posix) {
        return Ok(argument);
    }
    let cwd = process_cwd(context)?;
    let resolved =
        algo::win32::resolve_strings(&[path], &cwd, |device| drive_cwd(context, &cwd, device));
    let result = algo::win32_normalize::to_namespaced_path(&resolved);
    Ok(context.string_rooted(&result))
}

/// `parse(path)`: the path's root, dir, base, ext and name.
pub(super) fn parse_object(
    context: &mut NativeContext<'_>,
    args: &[RootId],
    flavor: Flavor,
) -> Result<RootId, RootedError> {
    let Some(argument) = args.first().copied() else {
        return Err(path_type_error(context, "path", "undefined")?);
    };
    let path = argument_string(context, argument, 0, Method::Parse)?;
    let parts = algo::parts::parse_str(&path, matches!(flavor, Flavor::Win32));
    let object = context.object_rooted()?;
    for (key, value) in [
        ("root", parts.root),
        ("dir", parts.dir),
        ("base", parts.base),
        ("ext", parts.ext),
        ("name", parts.name),
    ] {
        set_checked_string(context, object, key, &value, "install Path property ")?;
    }
    Ok(object)
}

/// `matchesGlob(path, pattern)`: both arguments must be strings.
pub(super) fn matches_glob(
    context: &mut NativeContext<'_>,
    args: &[RootId],
    flavor: Flavor,
) -> Result<RootId, RootedError> {
    let windows = matches!(flavor, Flavor::Win32);
    let mut values = Vec::with_capacity(BINARY_ARITY);
    for (index, argument) in args.iter().take(BINARY_ARITY).enumerate() {
        let Some(value) = context.string_text(*argument)? else {
            let name = if index == 0 { "path" } else { "pattern" };
            return Err(path_type_error(context, name, "an instance of Object")?);
        };
        values.push(value);
    }
    if values.len() < BINARY_ARITY {
        let name = if values.is_empty() { "path" } else { "pattern" };
        return Err(path_type_error(context, name, "undefined")?);
    }
    Ok(context.boolean(path_matches_glob(&values[0], &values[1], windows)))
}

/// POSIX `resolve`, which validates from the right and stops at the first absolute path.
pub(super) fn posix_resolve(
    context: &mut NativeContext<'_>,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    if let Some(cwd) = absolute_cwd_alone(context, args)? {
        return Ok(context.string_rooted(&cwd));
    }
    let (paths, absolute) = resolve_suffix(context, args)?;
    let cwd = if absolute {
        String::new()
    } else {
        process_cwd(context)?
    };
    let result = algo::posix::resolve_strings(&paths, &cwd);
    Ok(context.string_rooted(&result))
}

/// The working directory, when `resolve` names no path or a lone `""` or `"."` and that
/// directory is absolute: a fully resolved prefix never queries it otherwise.
fn absolute_cwd_alone(
    context: &mut NativeContext<'_>,
    args: &[RootId],
) -> Result<Option<String>, RootedError> {
    let single_dot = if args.len() == 1 {
        context
            .string_text(args[0])?
            .is_some_and(|value| value.is_empty() || value == ".")
    } else {
        false
    };
    if !(args.is_empty() || single_dot) {
        return Ok(None);
    }
    let cwd = process_cwd(context)?;
    Ok(cwd.starts_with('/').then_some(cwd))
}

/// The arguments from the last absolute path on, in order, and whether one was absolute.
fn resolve_suffix(
    context: &mut NativeContext<'_>,
    args: &[RootId],
) -> Result<(Vec<String>, bool), RootedError> {
    let mut paths = Vec::new();
    let mut absolute = false;
    for (index, argument) in args.iter().enumerate().rev() {
        let path = argument_string(context, *argument, index, Method::Resolve)?;
        absolute = path.starts_with('/');
        paths.push(path);
        if absolute {
            break;
        }
    }
    paths.reverse();
    Ok((paths, absolute))
}

/// `isAbsolute(path)`: the first argument, read as the path.
pub(super) fn is_absolute(
    context: &mut NativeContext<'_>,
    args: &[RootId],
    flavor: Flavor,
) -> Result<RootId, RootedError> {
    let path = single_path(context, args, Method::IsAbsolute)?;
    let result = algo::common::is_absolute(&path, matches!(flavor, Flavor::Win32));
    Ok(context.boolean(result))
}

/// The first argument read as the path of a method that takes one; `undefined` throws.
fn single_path(
    context: &mut NativeContext<'_>,
    args: &[RootId],
    method: Method,
) -> Result<String, RootedError> {
    let Some(&argument) = args.first() else {
        return Err(path_type_error(context, "path", "undefined")?);
    };
    argument_string(context, argument, 0, method)
}

/// The string algorithms: their path arguments read as strings, then their result.
pub(super) fn string_path_operation(
    context: &mut NativeContext<'_>,
    args: &[RootId],
    flavor: Flavor,
    method: StringMethod,
) -> Result<RootId, RootedError> {
    let arguments = &args[..method.argument_count(args.len())];
    let path_arguments = &arguments[..method.path_count(arguments.len())];
    if method.requires_path() && path_arguments.is_empty() {
        return Err(path_type_error(context, "path", "undefined")?);
    }
    let paths = path_arguments
        .iter()
        .enumerate()
        .map(|(index, argument)| argument_string(context, *argument, index, Method::from(method)))
        .collect::<Result<Vec<_>, _>>()?;
    let suffix = if matches!(method, StringMethod::Basename) {
        basename_suffix(context, arguments)?
    } else {
        None
    };
    let result = string_result(context, flavor, method, &paths, suffix.as_deref())?;
    Ok(context.string_rooted(&result))
}

/// `basename(path, suffix)`: the suffix when it is a string, none when it is `undefined`.
fn basename_suffix(
    context: &mut NativeContext<'_>,
    arguments: &[RootId],
) -> Result<Option<String>, RootedError> {
    match arguments.get(1).copied() {
        Some(argument)
            if context
                .rooted_value(argument)
                .is_some_and(|value| value.is_undefined()) =>
        {
            Ok(None)
        }
        Some(argument) => Ok(Some(argument_string(
            context,
            argument,
            1,
            Method::Basename,
        )?)),
        None => Ok(None),
    }
}

fn string_result(
    context: &mut NativeContext<'_>,
    flavor: Flavor,
    method: StringMethod,
    paths: &[String],
    suffix: Option<&str>,
) -> Result<String, RootedError> {
    match flavor {
        Flavor::Posix => posix_result(context, method, paths, suffix),
        Flavor::Win32 => win32_result(context, method, paths, suffix),
    }
}

fn posix_result(
    context: &mut NativeContext<'_>,
    method: StringMethod,
    paths: &[String],
    suffix: Option<&str>,
) -> Result<String, RootedError> {
    Ok(match method {
        StringMethod::Join => algo::posix::join_strings(paths),
        StringMethod::Relative => posix_relative(context, paths)?,
        StringMethod::Basename => algo::parts::basename_str(&paths[0], suffix, false),
        StringMethod::Dirname => algo::posix::dirname_str(&paths[0]),
        StringMethod::Extname => algo::parts::extname_str(&paths[0], false),
        StringMethod::Normalize => algo::posix::normalize_str(&paths[0]),
    })
}

fn win32_result(
    context: &mut NativeContext<'_>,
    method: StringMethod,
    paths: &[String],
    suffix: Option<&str>,
) -> Result<String, RootedError> {
    Ok(match method {
        StringMethod::Join => algo::win32_extra::join_strings(paths),
        StringMethod::Relative => win32_relative(context, paths)?,
        StringMethod::Basename => algo::parts::basename_str(&paths[0], suffix, true),
        StringMethod::Dirname => algo::win32_extra::dirname_str(&paths[0]),
        StringMethod::Extname => algo::parts::extname_str(&paths[0], true),
        StringMethod::Normalize => algo::win32_normalize::normalize_str(&paths[0]),
    })
}

/// Win32 `resolve`'s operation: every argument is a path.
pub(super) fn win32_resolve_operation(
    context: &mut NativeContext<'_>,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let paths = args
        .iter()
        .enumerate()
        .map(|(index, argument)| argument_string(context, *argument, index, Method::Resolve))
        .collect::<Result<Vec<_>, _>>()?;
    let result = win32_resolve(context, &paths)?;
    Ok(context.string_rooted(&result))
}

/// Win32 `resolve`: each drive's own working directory where a path names one.
fn win32_resolve(context: &mut NativeContext<'_>, paths: &[String]) -> Result<String, RootedError> {
    let cwd = process_cwd(context)?;
    Ok(algo::win32::resolve_strings(paths, &cwd, |device| {
        drive_cwd(context, &cwd, device)
    }))
}

fn posix_relative(
    context: &mut NativeContext<'_>,
    paths: &[String],
) -> Result<String, RootedError> {
    let cwd = process_cwd(context)?;
    let (from, to) = relative_endpoints(paths);
    Ok(algo::posix::relative_strings(from, to, &cwd))
}

fn win32_relative(
    context: &mut NativeContext<'_>,
    paths: &[String],
) -> Result<String, RootedError> {
    let cwd = process_cwd(context)?;
    let (from, to) = relative_endpoints(paths);
    Ok(algo::win32_extra::relative_strings(
        from,
        to,
        &cwd,
        |device| drive_cwd(context, &cwd, device),
    ))
}

/// `relative(from, to)`'s two endpoints, each `undefined` where it is missing.
fn relative_endpoints(paths: &[String]) -> (&str, &str) {
    let from = paths.first().map_or("undefined", String::as_str);
    let to = paths.get(1).map_or("undefined", String::as_str);
    (from, to)
}
