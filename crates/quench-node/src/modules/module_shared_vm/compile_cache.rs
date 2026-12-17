//! The compile-cache surface of `module`: quench has no cache, so every enable request reports
//! its status, and flushing or locating the cache is a no-op.

use super::*;
use crate::modules::node_errors_shared_vm::{throw_plain_coded, ErrorClass};

/// `module.constants.compileCacheStatus`.
pub(super) const COMPILE_CACHE_STATUS: &[(&str, f64)] = &[
    ("FAILED", 0.0),
    ("ENABLED", 1.0),
    ("ALREADY_ENABLED", 2.0),
    ("DISABLED", 3.0),
];
const COMPILE_CACHE_FAILED: f64 = 0.0;
const COMPILE_CACHE_DISABLED: f64 = 3.0;

fn compile_cache_result(
    context: &mut NativeContext<'_>,
    status: f64,
    message: Option<&str>,
) -> Result<RootId, RootedError> {
    let result = context.object_rooted()?;
    let status = context.number(status);
    set_checked(context, result, "status", status, "install module.")?;
    if let Some(message) = message {
        let message = context.string_rooted(message);
        set_checked(context, result, "message", message, "install module.")?;
    }
    Ok(result)
}

/// `module.enableCompileCache([directory | options])`: quench has no compile cache, so a
/// valid request reports `FAILED`, or `DISABLED` under `NODE_DISABLE_COMPILE_CACHE`.
pub(crate) fn enable_compile_cache(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let options = args.first().copied().unwrap_or_else(|| context.undefined());
    validate_cache_options(context, options)?;
    if process_env(context, "NODE_DISABLE_COMPILE_CACHE")?.is_some_and(|value| !value.is_empty()) {
        return disabled_cache_result(context);
    }
    compile_cache_result(
        context,
        COMPILE_CACHE_FAILED,
        Some("Compile cache is not supported by this runtime."),
    )
}

/// Rejects `null` options, options that are neither undefined, an object nor a string, and a
/// `directory` that is neither undefined nor a string.
fn validate_cache_options(
    context: &mut NativeContext<'_>,
    options: RootId,
) -> Result<(), RootedError> {
    let undefined = context
        .rooted_value(options)
        .is_some_and(|value| value.is_undefined());
    let null = context
        .rooted_value(options)
        .is_some_and(|value| value.is_null());
    let object = context.is_object_rooted(options)?;
    if null || (!undefined && !object && context.string_text(options)?.is_none()) {
        return Err(invalid_directory(context));
    }
    let directory = if object {
        get(context, options, "directory")?
    } else {
        options
    };
    if !context
        .rooted_value(directory)
        .is_some_and(|value| value.is_undefined())
        && context.string_text(directory)?.is_none()
    {
        return Err(invalid_directory(context));
    }
    Ok(())
}

/// The `ERR_INVALID_ARG_TYPE` error for a `directory` that is not a string.
fn invalid_directory(context: &mut NativeContext<'_>) -> RootedError {
    throw_plain_coded(
        context,
        ErrorClass::TypeError,
        crate::modules::codes::INVALID_ARG_TYPE,
        "The \"directory\" argument must be of type string.",
    )
}

/// The disabled result under `NODE_DISABLE_COMPILE_CACHE`, which also reports itself under
/// `NODE_DEBUG_NATIVE=COMPILE_CACHE`.
fn disabled_cache_result(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    if process_env(context, "NODE_DEBUG_NATIVE")?
        .unwrap_or_default()
        .contains("COMPILE_CACHE")
    {
        eprintln!("Disabled by NODE_DISABLE_COMPILE_CACHE");
    }
    compile_cache_result(context, COMPILE_CACHE_DISABLED, None)
}

/// `module.flushCompileCache()`: nothing to flush.
pub(crate) fn flush_compile_cache(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    Ok(context.undefined())
}

/// `module.getCompileCacheDir()`: no cache directory is ever active.
pub(crate) fn get_compile_cache_dir(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    Ok(context.undefined())
}
