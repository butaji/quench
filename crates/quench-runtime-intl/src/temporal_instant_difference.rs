use crate::intl_prelude::*;
use crate::temporal_difference_options::{DEFAULT_ROUNDING_INCREMENT, DEFAULT_ROUNDING_MODE, DifferenceOptionValues, read_difference_option_values, strip_unit_plural};
use quench_temporal::RoundingMode;

pub(crate) const NANOSECONDS_PER_HOUR: i128 = 3_600_000_000_000;
pub(crate) const NANOSECONDS_PER_MINUTE: i128 = 60_000_000_000;
use quench_runtime::units::NANOSECONDS_PER_MILLISECOND;
use quench_runtime::units::NANOSECONDS_PER_SECOND;
pub(crate) const NANOSECONDS_PER_MICROSECOND: i128 = 1_000;
const UNITS: [(&str, i128, usize); 6] = [
    ("hour", NANOSECONDS_PER_HOUR, 4),
    ("minute", NANOSECONDS_PER_MINUTE, 5),
    ("second", NANOSECONDS_PER_SECOND, 6),
    ("millisecond", NANOSECONDS_PER_MILLISECOND, 7),
    ("microsecond", NANOSECONDS_PER_MICROSECOND, 8),
    ("nanosecond", 1, 9),
];
const DEFAULT_SMALLEST_UNIT: &str = "nanosecond";
const DEFAULT_LARGEST_UNIT: &str = "second";
pub(crate) const TEMPORAL_DURATION_FIELDS: usize = 10;
const MAX_HOUR_INCREMENT: i128 = 24;
const MAX_MINUTE_OR_SECOND_INCREMENT: i128 = 60;
const MAX_SUBSECOND_INCREMENT: i128 = 1_000;

pub(super) fn since(vm: &mut Vm, p: &ResidualProgram, this: Value, args: &[Value]) -> Result<Value, JsError> {
    difference(vm, p, this, args, |left, right| left - right)
}

pub(super) fn until(vm: &mut Vm, p: &ResidualProgram, this: Value, args: &[Value]) -> Result<Value, JsError> {
    difference(vm, p, this, args, |left, right| right - left)
}

fn difference(
    vm: &mut Vm,
    p: &ResidualProgram,
    this: Value,
    args: &[Value],
    delta_of: fn(i128, i128) -> i128,
) -> Result<Value, JsError> {
    let left = vm.temporal_instant_epoch(p, this)?;
    let right = vm.temporal_instant_input(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
    let delta = delta_of(left, right);
    let options =
        read_difference_option_values(vm, p, args.get(1).copied().unwrap_or(Value::UNDEFINED))?;
    let (smallest, largest, increment, mode) = normalize_options(options);
    let smallest = unit(vm, p, &smallest)?;
    let largest = unit(vm, p, &largest)?;
    validate_units(vm, p, smallest, largest, increment)?;
    let quantum = smallest.1 * increment as i128;
    let rounded = quench_temporal::round_temporal_nanoseconds(delta, quantum, mode) * quantum;
    let fields = decompose(rounded, smallest, largest);
    vm.make_temporal_duration(p, fields)
}

fn normalize_options(mut options: DifferenceOptionValues) -> (String, String, f64, RoundingMode) {
    let smallest = options
        .smallest_unit
        .take()
        .unwrap_or_else(|| DEFAULT_SMALLEST_UNIT.into());
    let largest = options.largest_unit.take().unwrap_or_else(|| {
        if matches!(smallest.as_str(), "hour" | "hours" | "minute" | "minutes") {
            smallest.clone()
        } else {
            DEFAULT_LARGEST_UNIT.into()
        }
    });
    (
        strip_unit_plural(&smallest).into(),
        strip_unit_plural(&largest).into(),
        options
            .increment
            .map_or(DEFAULT_ROUNDING_INCREMENT, f64::trunc),
        options.rounding_mode.unwrap_or(DEFAULT_ROUNDING_MODE),
    )
}

fn unit(
    vm: &mut Vm,
    p: &ResidualProgram,
    value: &str,
) -> Result<(&'static str, i128, usize), JsError> {
    UNITS
        .iter()
        .find(|(name, _, _)| *name == value)
        .copied()
        .ok_or_else(|| vm.range_error(p, "Invalid time unit".into()))
}

fn validate_units(
    vm: &mut Vm,
    p: &ResidualProgram,
    smallest: (&str, i128, usize),
    largest: (&str, i128, usize),
    increment: f64,
) -> Result<(), JsError> {
    let maximum = increment_limit(smallest.0);
    if !increment.is_finite() || increment < 1.0 || increment as i128 >= maximum {
        return Err(vm.range_error(p, "Invalid roundingIncrement".into()));
    }
    if maximum % increment as i128 != 0 {
        return Err(vm.range_error(p, "Invalid roundingIncrement".into()));
    }
    if largest.1 < smallest.1 {
        return Err(vm.range_error(p, "Invalid unit relationship".into()));
    }
    Ok(())
}

fn increment_limit(unit: &str) -> i128 {
    match unit {
        "hour" => MAX_HOUR_INCREMENT,
        "minute" | "second" => MAX_MINUTE_OR_SECOND_INCREMENT,
        "millisecond" | "microsecond" | "nanosecond" => MAX_SUBSECOND_INCREMENT,
        _ => 0,
    }
}

fn decompose(
    mut delta: i128,
    smallest: (&str, i128, usize),
    largest: (&str, i128, usize),
) -> [f64; TEMPORAL_DURATION_FIELDS] {
    let mut fields = [0.0; TEMPORAL_DURATION_FIELDS];
    for (_, scale, index) in UNITS
        .iter()
        .copied()
        .filter(|unit| unit.1 <= largest.1 && unit.1 >= smallest.1)
    {
        fields[index] = (delta / scale) as f64;
        delta %= scale;
        if scale == smallest.1 {
            break;
        }
    }
    fields
}
