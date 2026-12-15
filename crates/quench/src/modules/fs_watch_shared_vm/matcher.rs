//! The `ignore` option compiled into a native matcher.
use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use super::*;

pub(super) fn ignore_matcher(
    context: &mut NativeContext<'_>,
    value: RootId,
) -> Result<RootId, RootedError> {
    if is_nullish(context, value) {
        return Ok(context.null());
    }
    let is_array = context.is_array_rooted(value)?;
    let values = ignore_values(context, value, is_array)?;
    let mut compiled = Vec::with_capacity(values.len());
    for (index, value) in values.into_iter().enumerate() {
        let name = if is_array {
            format!("options.ignore[{index}]")
        } else {
            "options.ignore".into()
        };
        compiled.push(compile_ignore_entry(context, value, &name)?);
    }
    let array = context.array_rooted(&compiled)?;
    let native = context
        .host_function_with_data(crate::host::shared_vm::operation!("fsWatchIgnore"), array)?;
    Ok(native)
}

/// The entries of an array-valued `ignore`, or the value itself.
fn ignore_values(
    context: &mut NativeContext<'_>,
    value: RootId,
    is_array: bool,
) -> Result<Vec<RootId>, RootedError> {
    if !is_array {
        return Ok(vec![value]);
    }
    let length = get(context, value, "length")?;
    let length = context
        .rooted_value(length)
        .and_then(Value::as_number)
        .unwrap_or(0.0) as usize;
    let mut values = Vec::with_capacity(length);
    for index in 0..length {
        let key = context.string_rooted(&index.to_string());
        values.push(context.get_property_rooted(value, key)?);
    }
    Ok(values)
}

fn compile_ignore_entry(
    context: &mut NativeContext<'_>,
    value: RootId,
    name: &str,
) -> Result<RootId, RootedError> {
    if let Some(pattern) = context.string_text(value)? {
        return compile_ignore_pattern(context, &pattern, name);
    }
    if context.has_builtin_brand_rooted(value, BuiltinBrand::RegExp)? {
        return context.host_function_with_data(
            crate::host::shared_vm::operation!("fsWatchIgnoreRegExp"),
            value,
        );
    }
    if context.is_callable_rooted(value)? {
        return Ok(value);
    }
    let error = super::super::util_shared_vm::argument_type_error_with_expected(
        context,
        value,
        name,
        "one of type string or function or an instance of RegExp",
    )?;
    Err(super::super::net_options_shared_vm::validator_error(
        context,
        error,
        crate::modules::codes::INVALID_ARG_TYPE,
    )?)
}

fn compile_ignore_pattern(
    context: &mut NativeContext<'_>,
    pattern: &str,
    name: &str,
) -> Result<RootId, RootedError> {
    if pattern.is_empty() {
        return Err(empty_pattern_error(context, name)?);
    }
    let state = node_state(context);
    let api = state
        .borrow()
        .modules
        .fs_watch
        .api
        .ok_or_else(|| RootedError::host("watch API missing"))?;
    let constructor = get(context, api, "regexpConstructor")?;
    let source = super::super::path_glob::Glob::new(pattern).regex_source();
    let source = context.string_rooted(&source);
    let flags = context.string_rooted("u");
    let regexp = context.construct_rooted(constructor, constructor, &[source, flags])?;
    let data = context.object_rooted()?;
    install_members(
        context,
        data,
        &[
            Member::Data(Key::Name("regexp"), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[regexp],
    )?;
    let basename = context.boolean(!pattern.contains('/'));
    install_members(
        context,
        data,
        &[
            Member::Data(Key::Name("basename"), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[basename],
    )?;
    let dot = context.boolean(pattern.starts_with('.'));
    install_members(
        context,
        data,
        &[
            Member::Data(Key::Name("dot"), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[dot],
    )?;
    context.host_function_with_data(
        crate::host::shared_vm::operation!("fsWatchIgnorePattern"),
        data,
    )
}

fn empty_pattern_error(
    context: &mut NativeContext<'_>,
    name: &str,
) -> Result<RootedError, RootedError> {
    let error = context.type_error_rooted(&format!(
        "The property '{name}' must be a non-empty string. Received ''"
    ))?;
    super::super::node_errors_shared_vm::decorate_type_error(
        context,
        error,
        crate::modules::codes::INVALID_ARG_VALUE,
    )?;
    super::super::node_errors_shared_vm::hide_type_error(
        context,
        error,
        crate::modules::codes::INVALID_ARG_VALUE,
    )?;
    Ok(context.throw(error))
}
