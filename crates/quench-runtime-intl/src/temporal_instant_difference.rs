use crate::intl_prelude::*;
use crate::temporal_difference_options::{DEFAULT_ROUNDING_INCREMENT, DEFAULT_ROUNDING_MODE, DifferenceOptionValues, read_difference_option_values};
use quench_temporal::{OptionEnum, RoundingMode, TemporalUnit};
use crate::temporal_date_arithmetic::{DURATION_DAYS_FIELD, balance_time};

const DEFAULT_SMALLEST_UNIT: &str = "nanosecond";
const DEFAULT_LARGEST_UNIT: &str = "second";
pub(crate) const TEMPORAL_DURATION_FIELDS: usize = 10;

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
        smallest,
        largest,
        options
            .increment
            .map_or(DEFAULT_ROUNDING_INCREMENT, f64::trunc),
        options.rounding_mode.unwrap_or(DEFAULT_ROUNDING_MODE),
    )
}

/// A time unit from an hour down to a nanosecond, with its length and largest rounding increment.
fn unit(vm: &mut Vm, p: &ResidualProgram, value: &str) -> Result<(TemporalUnit, i128, i128), JsError> {
    TemporalUnit::from_spelling(value)
        .filter(|unit| *unit >= TemporalUnit::Hour)
        .and_then(|unit| Some((unit, unit.nanoseconds()?, unit.increment_limit()?)))
        .ok_or_else(|| vm.range_error(p, "Invalid time unit".into()))
}

fn validate_units(
    vm: &mut Vm,
    p: &ResidualProgram,
    smallest: (TemporalUnit, i128, i128),
    largest: (TemporalUnit, i128, i128),
    increment: f64,
) -> Result<(), JsError> {
    let maximum = smallest.2;
    if !increment.is_finite() || increment < 1.0 || increment as i128 >= maximum {
        return Err(vm.range_error(p, "Invalid roundingIncrement".into()));
    }
    if maximum % increment as i128 != 0 {
        return Err(vm.range_error(p, "Invalid roundingIncrement".into()));
    }
    if largest.0 > smallest.0 {
        return Err(vm.range_error(p, "Invalid unit relationship".into()));
    }
    Ok(())
}

fn decompose(
    delta: i128,
    smallest: (TemporalUnit, i128, i128),
    largest: (TemporalUnit, i128, i128),
) -> [f64; TEMPORAL_DURATION_FIELDS] {
    let mut fields = [0.0; TEMPORAL_DURATION_FIELDS];
    let balanced = balance_time(
        delta,
        largest.0 as usize - DURATION_DAYS_FIELD,
        smallest.0 as usize - DURATION_DAYS_FIELD,
    );
    for (slot, value) in fields[DURATION_DAYS_FIELD..].iter_mut().zip(balanced) {
        *slot = value as f64;
    }
    fields
}
