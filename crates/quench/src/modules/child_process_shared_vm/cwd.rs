//! Working directory of a child: its validation as a path, and the launch boundary that
//! resolves it against the logical process directory.
use super::*;
use crate::modules::node_errors_shared_vm::{ErrorClass, throw_plain_coded};

/// Resolve the OS launch boundary against the logical process directory after
/// guest argument/environment hooks finish. Keep kernel symlink resolution.
pub(super) fn child_cwd(
    context: &mut NativeContext<'_>,
    command: &mut Command,
    requested: Option<&str>,
) -> std::io::Result<()> {
    let cwd = node_state(context).borrow().cwd.clone();
    cwd.configure_child_command(command, requested)
}

/// Node validates cwd as a filesystem path, including branded file URLs.
pub(super) fn property_cwd(
    context: &mut NativeContext<'_>,
    options: RootId,
) -> Result<Option<String>, RootedError> {
    // Public child-process entry points snapshot own options. Keep the launch
    // boundary defensive as well: a raw/internal caller must not inherit cwd
    // from a polluted Object.prototype. Read the property only after proving
    // it is own so own accessors still observe Node's normal getter behavior.
    let key = context.string_rooted("cwd");
    let descriptor = context.own_property_descriptor_rooted(options, key)?;
    if is_undefined_root(context, descriptor) {
        return Ok(None);
    }
    let value = context.get_property_rooted(options, key)?;
    let value = validate_cwd(context, value)?;
    if is_nullish(context, value) {
        return Ok(None);
    }
    Ok(Some(context.to_string(value)?))
}

pub(crate) fn validate_cwd(
    context: &mut NativeContext<'_>,
    value: RootId,
) -> Result<RootId, RootedError> {
    if is_nullish(context, value) {
        return Ok(value);
    }
    if let Some(path) = context.string_text(value)? {
        reject_cwd_null(context, value, path.as_bytes().contains(&0))?;
        return Ok(value);
    }
    if crate::modules::url_shared_vm::url_argument_text(context, value)?.is_some() {
        let undefined = context.undefined();
        let converted =
            crate::modules::url_shared_vm::file_url_to_path(context, undefined, &[value])?;
        let path = context
            .string_text(converted)?
            .ok_or_else(|| RootedError::host("file URL cwd is not a string"))?;
        reject_cwd_null(context, converted, path.as_bytes().contains(&0))?;
        return Ok(converted);
    }
    if context.has_builtin_brand_rooted(value, quench_runtime::BuiltinBrand::Uint8Array)? {
        let bytes = context
            .view_bytes_rooted(value)
            .ok_or_else(|| RootedError::host("cwd byte view unavailable"))?;
        reject_cwd_null(context, value, bytes.contains(&0))?;
        return Ok(value);
    }
    Err(
        crate::modules::util_shared_vm::argument_type_error_with_expected(
            context,
            value,
            "options.cwd",
            "of type string or an instance of Buffer or URL",
        )?,
    )
}

fn reject_cwd_null(
    context: &mut NativeContext<'_>,
    value: RootId,
    contains_null: bool,
) -> Result<(), RootedError> {
    if !contains_null {
        return Ok(());
    }
    let inspect = crate::modules::util_shared_vm::internal_inspect(context)?;
    let undefined = context.undefined();
    let detail = context.call_rooted(inspect, undefined, &[value])?;
    let detail = context.to_string(detail)?;
    Err(throw_plain_coded(
        context,
        ErrorClass::TypeError,
        crate::modules::codes::INVALID_ARG_VALUE,
        &format!(
            "The property 'options.cwd' must be a string, Uint8Array, or URL without null bytes. Received {detail}"
        ),
    ))
}
