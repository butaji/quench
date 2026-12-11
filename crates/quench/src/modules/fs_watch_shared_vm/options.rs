//! Watch options normalization: copies the caller's options object and validates its fields.
use super::*;

pub(super) fn clone_options(
    context: &mut NativeContext<'_>,
    value: RootId,
) -> Result<RootId, RootedError> {
    let options = context.object_rooted()?;
    if is_nullish(context, value) || context.is_callable_rooted(value)? {
        return Ok(options);
    }
    if context.string_text(value)?.is_some() {
        define(context, options, "encoding", value)?;
        return Ok(options);
    }
    if !context.is_object_rooted(value)? {
        return Err(
            super::super::util_shared_vm::argument_type_error_with_expected(
                context,
                value,
                "options",
                "of type string or an instance of Object",
            )?,
        );
    }
    validate_options(context, value)?;
    // copyObject uses for-in: inherited enumerable strings and nonenumerable shadows.
    for key in for_in_keys(context, value)? {
        let entry = context.get_property_rooted(value, key)?;
        context.set_property_rooted(options, key, entry, options)?;
    }
    Ok(options)
}

/// getOptions validates original properties before copyObject enumerates them.
fn validate_options(context: &mut NativeContext<'_>, value: RootId) -> Result<(), RootedError> {
    let encoding = get(context, value, "encoding")?;
    if context.string_text(encoding)?.as_deref() != Some("buffer") {
        let encoding = get(context, value, "encoding")?;
        validate_encoding(context, encoding)?;
    }
    let signal = get(context, value, "signal")?;
    if !context
        .rooted_value(signal)
        .is_some_and(|value| value.is_undefined())
    {
        let signal = get(context, value, "signal")?;
        super::super::util_shared_vm::validate_abort_signal(context, signal, "options.signal")?;
    }
    Ok(())
}

/// The enumerable string keys of `value` and its prototype chain, each name once.
fn for_in_keys(context: &mut NativeContext<'_>, value: RootId) -> Result<Vec<RootId>, RootedError> {
    let mut current = value;
    let mut seen = HashSet::new();
    let mut keys = Vec::new();
    while context.is_object_rooted(current)? && !is_nullish(context, current) {
        for key in context.own_keys_rooted(current)? {
            let Some(name) = context.string_text(key)? else {
                continue;
            };
            if !seen.insert(name) {
                continue;
            }
            let descriptor = context.own_property_descriptor_rooted(current, key)?;
            if context.is_object_rooted(descriptor)? && !is_nullish(context, descriptor) {
                let enumerable = get(context, descriptor, "enumerable")?;
                if context.truthy_rooted(enumerable)? {
                    keys.push(key);
                }
            }
        }
        current = context.prototype_rooted(current)?;
    }
    Ok(keys)
}

pub(super) fn validate_encoding(
    context: &mut NativeContext<'_>,
    value: RootId,
) -> Result<String, RootedError> {
    if !context.truthy_rooted(value)? {
        return Ok("utf8".into());
    }
    if let Some(name) = context.string_text(value)? {
        if name == "buffer" {
            return Ok(name);
        }
        if let Some(name) = super::super::buffer_codec::canonical_encoding(&name) {
            return Ok(name.into());
        }
    }
    let inspect = super::super::util_shared_vm::internal_inspect(context)?;
    let undefined = context.undefined();
    let detail = context.call_rooted(inspect, undefined, &[value])?;
    let detail = context.to_string(detail)?;
    let error = context.type_error_rooted(&format!(
        "The argument 'encoding' is invalid encoding. Received {detail}"
    ))?;
    super::super::node_errors_shared_vm::decorate_type_error(
        context,
        error,
        crate::modules::codes::INVALID_ARG_VALUE,
    )?;
    Err(context.throw(error))
}
