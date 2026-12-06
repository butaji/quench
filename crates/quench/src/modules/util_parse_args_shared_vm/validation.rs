//! The validation `parseArgs` makes of its arguments and option configs, with Node's messages.
use super::*;

fn type_error(
    c: &mut Context<'_>,
    value: RootId,
    name: &[u16],
    expected: &str,
) -> Result<RootedError, RootedError> {
    let error =
        crate::modules::util_shared_vm::argument_type_error_units(c, value, name, expected)?;
    crate::modules::net_options_shared_vm::validator_error(
        c,
        error,
        crate::modules::codes::INVALID_ARG_TYPE,
    )
}

pub(super) fn validate_object(
    c: &mut Context<'_>,
    value: RootId,
    name: &[u16],
) -> Result<(), RootedError> {
    if is_nullish(c, value) || !c.is_object_rooted(value)? || c.is_array_rooted(value)? {
        return Err(type_error(c, value, name, "object")?);
    }
    Ok(())
}

pub(super) fn validate_boolean(
    c: &mut Context<'_>,
    value: RootId,
    name: &[u16],
) -> Result<bool, RootedError> {
    match c.rooted_value(value).and_then(|v| v.as_bool()) {
        Some(value) => Ok(value),
        None => Err(type_error(c, value, name, "boolean")?),
    }
}

pub(super) fn validate_array(
    c: &mut Context<'_>,
    value: RootId,
    name: &[u16],
) -> Result<(), RootedError> {
    if !c.is_array_rooted(value)? {
        return Err(type_error(c, value, name, "Array")?);
    }
    Ok(())
}

fn validate_element(
    c: &mut Context<'_>,
    value: RootId,
    name: &[u16],
    string: bool,
) -> Result<(), RootedError> {
    if string {
        if c.string_code_units(value)?.is_none() {
            return Err(type_error(c, value, name, "string")?);
        }
    } else {
        validate_boolean(c, value, name)?;
    }
    Ok(())
}

fn validation_field(name: &[u16], suffix: &str) -> Vec<u16> {
    name.iter().copied().chain(suffix.encode_utf16()).collect()
}

/// Each option's config: its `type`, `short`, `multiple` and `default`.
pub(super) fn validate_options(
    c: &mut Context<'_>,
    op: Operations,
    options: RootId,
) -> Result<(), RootedError> {
    validate_object(c, options, &"options".encode_utf16().collect::<Vec<_>>())?;
    let entries = op.entries(c, options)?;
    let length = get(c, entries, "length")?;
    let length = c.to_number(length)? as usize;
    for index in 0..length {
        let entry = get(c, entries, &index.to_string())?;
        let key = get(c, entry, "0")?;
        let config = get(c, entry, "1")?;
        let mut label = "options.".encode_utf16().collect::<Vec<_>>();
        label.extend(c.to_string_code_units(key)?);
        validate_config(c, op, config, &label)?;
    }
    Ok(())
}

fn validate_config(
    c: &mut Context<'_>,
    op: Operations,
    config: RootId,
    label: &[u16],
) -> Result<(), RootedError> {
    validate_object(c, config, label)?;
    let string = validate_kind(c, op, config, label)?;
    validate_short(c, op, config, label)?;
    let multiple = validate_multiple(c, op, config, label)?;
    validate_default(c, op, config, label, string, multiple)
}

/// The option's `type`, which is `string` or `boolean`. Reports whether it is `string`.
fn validate_kind(
    c: &mut Context<'_>,
    op: Operations,
    config: RootId,
    label: &[u16],
) -> Result<bool, RootedError> {
    let kind = op.named(c, config, "type")?;
    let string = text_is(c, kind, "string")?;
    if !string && !text_is(c, kind, "boolean")? {
        let error = crate::modules::util_shared_vm::argument_type_error_with_expected_units(
            c,
            kind,
            &validation_field(label, ".type"),
            "('string|boolean')",
        )?;
        return Err(crate::modules::net_options_shared_vm::validator_error(
            c,
            error,
            crate::modules::codes::INVALID_ARG_TYPE,
        )?);
    }
    Ok(string)
}

/// `short`, when given, is a single character.
fn validate_short(
    c: &mut Context<'_>,
    op: Operations,
    config: RootId,
    label: &[u16],
) -> Result<(), RootedError> {
    let short_key = c.string_rooted("short");
    if !op.own(c, config, short_key)? {
        return Ok(());
    }
    let short = get(c, config, "short")?;
    let Some(units) = c.string_code_units(short)? else {
        return Err(type_error(
            c,
            short,
            &validation_field(label, ".short"),
            "string",
        )?);
    };
    if units.len() != 1 {
        return Err(crate::modules::util_shared_vm::argument_value_error_units(
            c,
            short,
            &validation_field(label, ".short"),
            "must be a single character",
        )?);
    }
    Ok(())
}

/// `multiple`, when given, is a boolean. Returns the option's `multiple` value.
fn validate_multiple(
    c: &mut Context<'_>,
    op: Operations,
    config: RootId,
    label: &[u16],
) -> Result<RootId, RootedError> {
    let multiple = op.named(c, config, "multiple")?;
    let key = c.string_rooted("multiple");
    if op.own(c, config, key)? {
        validate_boolean(c, multiple, &validation_field(label, ".multiple"))?;
    }
    Ok(multiple)
}

/// The `default`, when given: a list of elements for `multiple`, otherwise one element.
fn validate_default(
    c: &mut Context<'_>,
    op: Operations,
    config: RootId,
    label: &[u16],
    string: bool,
    multiple: RootId,
) -> Result<(), RootedError> {
    let default = op.named(c, config, "default")?;
    if undefined(c, default) {
        return Ok(());
    }
    let label = validation_field(label, ".default");
    if c.truthy_rooted(multiple)? {
        validate_default_list(c, default, &label, string)
    } else {
        validate_element(c, default, &label, string)
    }
}

/// A `multiple` default: the array, then each element.
fn validate_default_list(
    c: &mut Context<'_>,
    default: RootId,
    label: &[u16],
    string: bool,
) -> Result<(), RootedError> {
    validate_array(c, default, label)?;
    let mut index = 0_usize;
    loop {
        let length = get(c, default, "length")?;
        let position = c.number(index as f64);
        if !c.greater_than_rooted(length, position)? {
            break;
        }
        let value = get(c, default, &index.to_string())?;
        validate_element(
            c,
            value,
            &validation_field(label, &format!("[{index}]")),
            string,
        )?;
        index += 1;
    }
    Ok(())
}
