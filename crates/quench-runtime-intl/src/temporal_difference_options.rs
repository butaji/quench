//! The options of Temporal difference operations: the one home of the `largestUnit`,
//! `roundingIncrement`, `roundingMode` and `smallestUnit` reads, the rounding modes, and the
//! resolved settings a difference is computed with.

use crate::intl_prelude::*;

pub(crate) const ROUNDING_MODES: [&str; 9] = [
    "ceil",
    "floor",
    "expand",
    "trunc",
    "halfCeil",
    "halfFloor",
    "halfExpand",
    "halfTrunc",
    "halfEven",
];
pub(crate) const DEFAULT_ROUNDING_MODE: &str = "trunc";
pub(crate) const DEFAULT_ROUNDING_INCREMENT: f64 = 1.0;

/// The difference option values as read from the options object, before defaults and unit
/// validation.
#[derive(Default)]
pub(crate) struct DifferenceOptionValues {
    pub(crate) largest_unit: Option<String>,
    pub(crate) increment: Option<f64>,
    pub(crate) rounding_mode: Option<String>,
    pub(crate) smallest_unit: Option<String>,
}

/// The resolved settings a calendar or time difference is computed with.
pub(crate) struct DifferenceOptions {
    pub(crate) largest: &'static str,
    pub(crate) smallest: &'static str,
    pub(crate) increment: i128,
    pub(crate) rounding_mode: String,
}

/// Reads the difference options in spec order: `largestUnit`, `roundingIncrement`,
/// `roundingMode`, `smallestUnit`. An undefined options argument reads nothing.
pub(crate) fn read_difference_option_values(
    vm: &mut Vm,
    p: &ResidualProgram,
    options: Value,
) -> Result<DifferenceOptionValues, JsError> {
    if options.is_undefined() {
        return Ok(DifferenceOptionValues::default());
    }
    if !vm.is_object_like(options) {
        return Err(vm.type_error(p, "Invalid options".into()));
    }
    let largest_unit = read_string_option(vm, p, options, "largestUnit")?;
    let increment = read_number_option(vm, p, options, "roundingIncrement")?;
    let rounding_mode = read_string_option(vm, p, options, "roundingMode")?;
    let smallest_unit = read_string_option(vm, p, options, "smallestUnit")?;
    Ok(DifferenceOptionValues {
        largest_unit,
        increment,
        rounding_mode,
        smallest_unit,
    })
}

/// GetOption of a String: `options[name]` converted by ToString, `None` where undefined.
pub(crate) fn read_string_option(
    vm: &mut Vm,
    p: &ResidualProgram,
    options: Value,
    name: &str,
) -> Result<Option<String>, JsError> {
    let value = read_option(vm, p, options, name)?;
    if value.is_undefined() {
        Ok(None)
    } else {
        vm.to_string(p, value).map(Some)
    }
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

/// The units a Temporal difference may report, largest first.
pub(crate) const DIFFERENCE_UNITS: [&str; 10] = [
    "year",
    "month",
    "week",
    "day",
    "hour",
    "minute",
    "second",
    "millisecond",
    "microsecond",
    "nanosecond",
];

/// A unit name without its plural `s`.
pub(crate) fn strip_unit_plural(unit: &str) -> &str {
    unit.strip_suffix('s').unwrap_or(unit)
}
