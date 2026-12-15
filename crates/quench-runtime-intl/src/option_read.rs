//! The generic option readers. Every GetOption in the Temporal and Intl code reads through
//! these: a raw property, a string, a number, or a closed option enum.

use crate::intl_prelude::*;
use quench_temporal::{OptionEnum, Overflow};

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

/// The first of `names` that `bag` supplies a value for, `None` when all of them are undefined.
pub(crate) fn first_defined_option(
    vm: &mut Vm,
    p: &ResidualProgram,
    bag: Value,
    names: &[&'static str],
) -> Result<Option<&'static str>, JsError> {
    for &name in names {
        if !read_option(vm, p, bag, name)?.is_undefined() {
            return Ok(Some(name));
        }
    }
    Ok(None)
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

/// GetOption of `fractionalSecondDigits`: a number is floored and must lie in `0..=max`, and
/// `"auto"` or an undefined value is `None`.
pub(crate) fn read_fractional_second_digits(
    vm: &mut Vm,
    p: &ResidualProgram,
    options: Value,
    max: usize,
) -> Result<Option<usize>, JsError> {
    let value = read_option(vm, p, options, "fractionalSecondDigits")?;
    if value.is_undefined() {
        return Ok(None);
    }
    if value.as_number().is_some() {
        let digits = vm.to_number(p, value)?.floor();
        if !(0.0..=max as f64).contains(&digits) {
            return Err(vm.range_error(p, "Invalid fractionalSecondDigits".into()));
        }
        return Ok(Some(digits as usize));
    }
    let text = vm.to_string(p, value)?;
    if text != "auto" {
        return Err(vm.range_error(p, "Invalid fractionalSecondDigits".into()));
    }
    Ok(None)
}

/// GetOption of `overflow`: Constrain where the options are absent or `skip` is set (a
/// primitive options argument), else the option's value, Constrain by default.
pub(crate) fn read_overflow(
    vm: &mut Vm,
    p: &ResidualProgram,
    options: Value,
    skip: bool,
) -> Result<Overflow, JsError> {
    if options.is_undefined() || skip {
        return Ok(Overflow::Constrain);
    }
    Ok(get_option(vm, p, options, "overflow")?.unwrap_or(Overflow::Constrain))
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
