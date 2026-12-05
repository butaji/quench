//! Argument and option validation for the `vm` functions: Node's `validateObject`,
//! `validateInt32`, `validateBuffer`, `validateOneOf` and the reads of an `options` object.
use super::*;
use crate::modules::js::{Context, get};
use crate::modules::util_shared_vm::{
    argument_type_error, argument_type_error_with_expected, argument_value_error, validate_integer,
};
use quench_runtime::{RootId, RootedError, ValueType};

const BUFFER_SOURCE: &str = "an instance of Buffer, TypedArray, or DataView";
/// The position of a function's `options` argument.
pub(super) const OPTIONS_INDEX: usize = 2;

pub(super) fn kind(c: &Context<'_>, value: RootId) -> ValueType {
    c.value_type_rooted(value).unwrap_or(ValueType::Undefined)
}

pub(super) fn is_undefined(c: &Context<'_>, value: RootId) -> bool {
    kind(c, value) == ValueType::Undefined
}

/// `validateObject(value, name)`: an object, neither null, an array nor a function.
pub(super) fn validate_object(
    c: &mut Context<'_>,
    value: RootId,
    name: &str,
) -> Result<(), RootedError> {
    if kind(c, value) != ValueType::Object || c.is_array_rooted(value)? {
        return Err(argument_type_error(c, value, name, "Object")?);
    }
    Ok(())
}

pub(super) fn validate_int32(
    c: &mut Context<'_>,
    value: RootId,
    name: &str,
) -> Result<f64, RootedError> {
    let maximum = c.number(f64::from(i32::MAX));
    validate_integer(c, value, name, f64::from(i32::MIN), maximum)
}

/// `validateBuffer`: an ArrayBuffer view.
pub(super) fn validate_buffer_source(
    c: &mut Context<'_>,
    value: RootId,
    name: &str,
) -> Result<(), RootedError> {
    let global = c.global_root()?;
    let array_buffer = get(c, global, "ArrayBuffer")?;
    let is_view = get(c, array_buffer, "isView")?;
    let view = c.call_rooted(is_view, array_buffer, &[value])?;
    if !c.truthy_rooted(view)? {
        return Err(argument_type_error_with_expected(
            c,
            value,
            name,
            BUFFER_SOURCE,
        )?);
    }
    Ok(())
}

/// `validateOneOf(value, name, choices)` over string choices.
pub(super) fn validate_one_of<'a>(
    c: &mut Context<'_>,
    value: RootId,
    name: &str,
    choices: &[&'a str],
) -> Result<&'a str, RootedError> {
    let text = c.string_text(value)?;
    if let Some(choice) =
        text.and_then(|text| choices.iter().copied().find(|choice| *choice == text))
    {
        return Ok(choice);
    }
    let listed = choices
        .iter()
        .map(|choice| format!("'{choice}'"))
        .collect::<Vec<_>>()
        .join(", ");
    Err(argument_value_error(
        c,
        value,
        name,
        &format!("must be one of: {listed}"),
    )?)
}

/// An `options` argument: absent when undefined, otherwise an object.
pub(super) fn options_object(
    c: &mut Context<'_>,
    options: RootId,
) -> Result<Option<RootId>, RootedError> {
    if is_undefined(c, options) {
        return Ok(None);
    }
    validate_object(c, options, "options")?;
    Ok(Some(options))
}

/// `options[name]`; undefined without options.
pub(super) fn option(
    c: &mut Context<'_>,
    options: Option<RootId>,
    name: &str,
) -> Result<RootId, RootedError> {
    match options {
        Some(options) => get(c, options, name),
        None => Ok(c.undefined()),
    }
}

/// `options[name]`, or `default` when it is undefined.
pub(super) fn option_or(
    c: &mut Context<'_>,
    options: Option<RootId>,
    name: &str,
    default: RootId,
) -> Result<RootId, RootedError> {
    let value = option(c, options, name)?;
    Ok(if is_undefined(c, value) {
        default
    } else {
        value
    })
}

/// `importModuleDynamically`: a function or `vm.constants.USE_MAIN_CONTEXT_DEFAULT_LOADER`.
pub(super) fn validate_import_callback(
    c: &mut Context<'_>,
    value: RootId,
    name: &str,
) -> Result<(), RootedError> {
    if is_undefined(c, value) || c.is_callable_rooted(value)? {
        return Ok(());
    }
    let loader = constant_symbol(c, constant::USE_MAIN_CONTEXT_DEFAULT_LOADER.0)?;
    if c.strict_equal_rooted(value, loader)? {
        return Ok(());
    }
    Err(argument_type_error(c, value, name, "function")?)
}
