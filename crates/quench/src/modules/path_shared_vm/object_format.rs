//! `path.format(pathObject)`: the path a parsed object names, from its `dir` or `root`, and
//! its `base`, or else its `name` and `ext`.
use super::*;
use crate::modules::node_errors_shared_vm::ensure;
use crate::modules::node_errors_shared_vm::{ErrorClass, throw_plain_coded};
use crate::modules::single_quote::single_quoted;

pub(super) fn format_operation_result(
    context: &mut NativeContext<'_>,
    argument: Option<RootId>,
    flavor: Flavor,
) -> Result<RootId, RootedError> {
    let object = argument.unwrap_or_else(|| context.undefined());
    ensure(!context.is_object_rooted(object)?, || {
        non_object_error(context, object)?
    })?;
    let (directory, root) = directory_and_root(context, object)?;
    let base = format_base(context, object)?;
    let result = with_directory(context, directory, root, &base, flavor)?;
    Ok(context.string_rooted(&result))
}

/// `ERR_INVALID_ARG_TYPE` for a `pathObject` that is not an object.
fn non_object_error(
    context: &mut NativeContext<'_>,
    object: RootId,
) -> Result<RootedError, RootedError> {
    let received = received_description(context, object)?;
    Ok(throw_plain_coded(
        context,
        ErrorClass::TypeError,
        crate::modules::codes::INVALID_ARG_TYPE,
        &format!("The \"pathObject\" argument must be of type object. Received {received}"),
    ))
}

/// How a non-object argument is described in the error message.
fn received_description(
    context: &mut NativeContext<'_>,
    object: RootId,
) -> Result<String, RootedError> {
    let value = context.rooted_value(object);
    Ok(if value.is_some_and(|value| value.is_null()) {
        "null".to_owned()
    } else if value.is_some_and(|value| value.is_undefined()) {
        "undefined".to_owned()
    } else if let Some(boolean) = value.and_then(|value| value.as_bool()) {
        format!("type boolean ({boolean})")
    } else if value.is_some_and(|value| value.as_number().is_some()) {
        format!("type number ({})", context.to_string(object)?)
    } else if let Some(string) = context.string_text(object)? {
        format!("type string ({})", single_quoted(&string))
    } else {
        "an instance of Object".to_owned()
    })
}

/// The object's `dir` and `root`, read in that order, and the directory they choose: `dir`
/// when it is truthy, else `root`.
fn directory_and_root(
    context: &mut NativeContext<'_>,
    object: RootId,
) -> Result<(RootId, RootId), RootedError> {
    let dir = property(context, object, "dir")?;
    let root = property(context, object, "root")?;
    let directory = if context.truthy_rooted(dir)? {
        dir
    } else {
        root
    };
    Ok((directory, root))
}

/// The `base` when it is truthy, else the name and extension.
fn format_base(context: &mut NativeContext<'_>, object: RootId) -> Result<String, RootedError> {
    match truthy_property(context, object, "base")? {
        Some(base) => context.to_string(base),
        None => name_with_extension(context, object),
    }
}

/// `name` and `ext` joined with their dot; the extension keeps its own leading dot.
fn name_with_extension(
    context: &mut NativeContext<'_>,
    object: RootId,
) -> Result<String, RootedError> {
    let name = match truthy_property(context, object, "name")? {
        Some(name) => context.to_string(name)?,
        None => String::new(),
    };
    let Some(ext) = truthy_property(context, object, "ext")? else {
        return Ok(name);
    };
    let ext_text = context.to_string(ext)?;
    let first = property(context, ext, "0")?;
    if context.string_text(first)?.as_deref() == Some(".") {
        Ok(format!("{name}{ext_text}"))
    } else {
        Ok(format!("{name}.{ext_text}"))
    }
}

/// `directory` and `base` joined by the separator, unless the directory is empty or is the
/// root itself (`same_root`), which already ends in one.
fn with_directory(
    context: &mut NativeContext<'_>,
    directory: RootId,
    root: RootId,
    base: &str,
    flavor: Flavor,
) -> Result<String, RootedError> {
    if !context.truthy_rooted(directory)? {
        return Ok(base.to_owned());
    }
    let directory_text = context.to_string(directory)?;
    let same_root = context.same_value_rooted(directory, root)?;
    Ok(if same_root {
        format!("{directory_text}{base}")
    } else {
        format!("{directory_text}{}{base}", flavor.separator())
    })
}

fn property(
    context: &mut NativeContext<'_>,
    object: RootId,
    name: &str,
) -> Result<RootId, RootedError> {
    let key = context.string_rooted(name);
    context.get_property_rooted(object, key)
}

/// The named property, when it is truthy.
fn truthy_property(
    context: &mut NativeContext<'_>,
    object: RootId,
    name: &str,
) -> Result<Option<RootId>, RootedError> {
    let value = property(context, object, name)?;
    Ok(context.truthy_rooted(value)?.then_some(value))
}
