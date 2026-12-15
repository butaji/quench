//! The generic option readers. Every GetOption in the Temporal and Intl code reads through
//! these: a raw property, a string, a number, or a closed option enum.

use crate::intl_prelude::*;
use quench_temporal::OptionEnum;

/// `options[name]`.
pub(crate) fn read_option(
    vm: &mut Vm,
    p: &ResidualProgram,
    options: Value,
    name: &str,
) -> Result<Value, JsError> {
    let key = vm.intern_atom(name);
    vm.get_property(p, options, key)
}

/// ToString of an option value, `None` where it is undefined.
pub(crate) fn string_value(
    vm: &mut Vm,
    p: &ResidualProgram,
    value: Value,
) -> Result<Option<String>, JsError> {
    if value.is_undefined() {
        Ok(None)
    } else {
        vm.to_string(p, value).map(Some)
    }
}

/// GetOption of a String: `options[name]` converted by ToString, `None` where undefined.
pub(crate) fn read_string_option(
    vm: &mut Vm,
    p: &ResidualProgram,
    options: Value,
    name: &str,
) -> Result<Option<String>, JsError> {
    let value = read_option(vm, p, options, name)?;
    string_value(vm, p, value)
}

/// GetOption of a Number, not yet truncated: `options[name]` converted by ToNumber, `None`
/// where undefined.
pub(crate) fn read_number_option(
    vm: &mut Vm,
    p: &ResidualProgram,
    options: Value,
    name: &str,
) -> Result<Option<f64>, JsError> {
    let value = read_option(vm, p, options, name)?;
    if value.is_undefined() {
        Ok(None)
    } else {
        vm.to_number(p, value).map(Some)
    }
}

/// The variant of `T` that the value's string selects. Any other string is a RangeError naming
/// the option.
pub(crate) fn parse_option_value<T: OptionEnum>(
    vm: &mut Vm,
    p: &ResidualProgram,
    value: Value,
    name: &str,
) -> Result<T, JsError> {
    let text = vm.to_string(p, value)?;
    T::from_spelling(&text).ok_or_else(|| vm.range_error(p, format!("Invalid {name}")))
}

/// GetOption of a closed option: `options[name]` must be one of `T`'s spellings, `None` where
/// undefined.
pub(crate) fn get_option<T: OptionEnum>(
    vm: &mut Vm,
    p: &ResidualProgram,
    options: Value,
    name: &str,
) -> Result<Option<T>, JsError> {
    let value = read_option(vm, p, options, name)?;
    if value.is_undefined() {
        Ok(None)
    } else {
        parse_option_value(vm, p, value, name).map(Some)
    }
}
