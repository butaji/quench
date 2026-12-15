//! Watch options normalization: copies the caller's options object and validates its fields.
use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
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
        install_members(
            context,
            options,
            &[
                Member::Data(Key::Name("encoding"), DataValue::Capture(0)),
            ],
            Attrs::ENUMERABLE,
            &[value],
        )?;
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
    watch_encoding(context, encoding)?;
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

/// The encoding a watch names its files in: `utf8` when the option is falsy, else validated.
pub(super) fn watch_encoding(context: &mut NativeContext<'_>, value: RootId) -> Result<String, RootedError> {
    if !context.truthy_rooted(value)? {
        return Ok("utf8".into());
    }
    let encoding = crate::modules::util_shared_vm::validate_encoding(
        context,
        value,
        "encoding",
        crate::modules::util_shared_vm::Accepts::TextOrBuffer,
    )?;
    Ok(encoding.name().into())
}
