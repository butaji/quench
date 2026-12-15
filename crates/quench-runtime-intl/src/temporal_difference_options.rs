//! The options of Temporal difference operations: the one home of the `largestUnit`,
//! `roundingIncrement`, `roundingMode` and `smallestUnit` reads, and the resolved settings a
//! difference is computed with.

use crate::intl_prelude::*;
use quench_temporal::RoundingMode;
use crate::option_read::{get_option, read_number_option, read_string_option};

pub(crate) const DEFAULT_ROUNDING_MODE: RoundingMode = RoundingMode::Trunc;
/// The rounding mode of the Temporal `round` and `toString` operations when none is given.
pub(crate) const DEFAULT_ROUND_MODE: RoundingMode = RoundingMode::HalfExpand;
pub(crate) const DEFAULT_ROUNDING_INCREMENT: f64 = 1.0;

/// The difference option values as read from the options object, before defaults and unit
/// validation.
#[derive(Default)]
pub(crate) struct DifferenceOptionValues {
    pub(crate) largest_unit: Option<String>,
    pub(crate) increment: Option<f64>,
    pub(crate) rounding_mode: Option<RoundingMode>,
    pub(crate) smallest_unit: Option<String>,
}

/// The resolved settings a calendar or time difference is computed with.
pub(crate) struct DifferenceOptions {
    pub(crate) largest: &'static str,
    pub(crate) smallest: &'static str,
    pub(crate) increment: i128,
    pub(crate) rounding_mode: RoundingMode,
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
    let rounding_mode = get_option(vm, p, options, "roundingMode")?;
    let smallest_unit = read_string_option(vm, p, options, "smallestUnit")?;
    Ok(DifferenceOptionValues {
        largest_unit,
        increment,
        rounding_mode,
        smallest_unit,
    })
}

/// Reads the `roundingIncrement` difference option, truncated; `1` when missing.
pub(crate) fn read_difference_increment(
    vm: &mut Vm,
    p: &ResidualProgram,
    options: Value,
) -> Result<f64, JsError> {
    Ok(read_number_option(vm, p, options, "roundingIncrement")?
        .map_or(DEFAULT_ROUNDING_INCREMENT, f64::trunc))
}

/// Reads the `roundingMode` difference option; truncation when missing.
pub(crate) fn read_difference_rounding_mode(
    vm: &mut Vm,
    p: &ResidualProgram,
    options: Value,
) -> Result<RoundingMode, JsError> {
    Ok(get_option(vm, p, options, "roundingMode")?.unwrap_or(DEFAULT_ROUNDING_MODE))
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
