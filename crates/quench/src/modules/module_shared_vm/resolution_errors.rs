//! The coded errors module resolution throws (`ERR_INVALID_URL`, `ERR_MODULE_NOT_FOUND`, ...).

use super::*;
use crate::modules::node_errors_shared_vm::codes::Code;
use crate::modules::node_errors_shared_vm::{ErrorClass, throw_plain_coded};

pub(super) fn invalid_url(context: &mut NativeContext<'_>) -> Result<RootedError, RootedError> {
    Ok(throw_plain_coded(
        context,
        ErrorClass::TypeError,
        crate::modules::codes::INVALID_URL,
        "Invalid URL",
    ))
}

pub(super) fn invalid_url_scheme(
    context: &mut NativeContext<'_>,
) -> Result<RootedError, RootedError> {
    Ok(throw_plain_coded(
        context,
        ErrorClass::TypeError,
        crate::modules::codes::INVALID_URL_SCHEME,
        "The URL must be of scheme file",
    ))
}

pub(super) fn unsupported_resolve_request(
    context: &mut NativeContext<'_>,
    specifier: &str,
) -> Result<RootedError, RootedError> {
    Ok(throw_plain_coded(
        context,
        ErrorClass::TypeError,
        crate::modules::codes::UNSUPPORTED_RESOLVE_REQUEST,
        &format!(
            "Failed to resolve module specifier \"{specifier}\" from \"data:\": Invalid relative URL or base scheme is not hierarchical."
        ),
    ))
}

pub(super) fn module_not_found(
    context: &mut NativeContext<'_>,
    path: &std::path::Path,
    base: Option<&Path>,
) -> Result<RootedError, RootedError> {
    let from = base
        .map(|base| base.to_string_lossy().into_owned())
        .unwrap_or_else(|| "data:".to_owned());
    Ok(throw_plain_coded(
        context,
        ErrorClass::Error,
        crate::modules::codes::MODULE_NOT_FOUND,
        &format!(
            "Cannot find module '{}' imported from {from}",
            path.display()
        ),
    ))
}

pub(super) fn package_not_found(
    context: &mut NativeContext<'_>,
    specifier: &str,
    base: &Path,
) -> Result<RootedError, RootedError> {
    Ok(throw_plain_coded(
        context,
        ErrorClass::Error,
        crate::modules::codes::MODULE_NOT_FOUND,
        &format!(
            "Cannot find package '{specifier}' imported from {}",
            base.display()
        ),
    ))
}
