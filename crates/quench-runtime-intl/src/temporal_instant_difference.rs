use crate::intl_prelude::*;

pub(crate) const NANOSECONDS_PER_HOUR: i128 = 3_600_000_000_000;
pub(crate) const NANOSECONDS_PER_MINUTE: i128 = 60_000_000_000;
use quench_runtime::units::NANOSECONDS_PER_SECOND;
use quench_runtime::units::NANOSECONDS_PER_MILLISECOND;
pub(crate) const NANOSECONDS_PER_MICROSECOND: i128 = 1_000;
const UNITS: [(&str, i128, usize); 6] = [
    ("hour", NANOSECONDS_PER_HOUR, 4),
    ("minute", NANOSECONDS_PER_MINUTE, 5),
    ("second", NANOSECONDS_PER_SECOND, 6),
    ("millisecond", NANOSECONDS_PER_MILLISECOND, 7),
    ("microsecond", NANOSECONDS_PER_MICROSECOND, 8),
    ("nanosecond", 1, 9),
];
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
const DEFAULT_ROUNDING_MODE: &str = "trunc";
const DEFAULT_SMALLEST_UNIT: &str = "nanosecond";
const DEFAULT_LARGEST_UNIT: &str = "second";
pub(crate) const TEMPORAL_DURATION_FIELDS: usize = 10;
const MAX_HOUR_INCREMENT: i128 = 24;
const MAX_MINUTE_OR_SECOND_INCREMENT: i128 = 60;
const MAX_SUBSECOND_INCREMENT: i128 = 1_000;

pub(super) fn difference(
    vm: &mut Vm,
    p: &ResidualProgram,
    native: Native,
    this: Value,
    args: &[Value],
) -> Result<Value, JsError> {
    let left = vm.temporal_instant_epoch(p, this)?;
    let right = vm.temporal_instant_input(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
    let delta = difference_delta(left, right, native);
    let options = read_options(vm, p, args.get(1).copied())?;
    let (smallest, largest, increment, mode) = normalize_options(options);
    let smallest = unit(vm, p, &smallest)?;
    let largest = unit(vm, p, &largest)?;
    validate_units(vm, p, smallest, largest, increment, &mode)?;
    let quantum = smallest.1 * increment as i128;
    let rounded = quench_temporal::round_temporal_nanoseconds(delta, quantum, &mode) * quantum;
    let fields = decompose(rounded, smallest, largest);
    vm.make_temporal_duration(p, fields)
}

fn difference_delta(left: i128, right: i128, native: Native) -> i128 {
    match native {
        Native::TemporalInstantUntil => right - left,
        Native::TemporalInstantSince => left - right,
        _ => unreachable!("not an Instant difference native"),
    }
}

#[derive(Default)]
struct DifferenceOptions {
    largest_unit: Option<String>,
    increment: Option<f64>,
    rounding_mode: Option<String>,
    smallest_unit: Option<String>,
}

fn read_options(
    vm: &mut Vm,
    p: &ResidualProgram,
    options: Option<Value>,
) -> Result<DifferenceOptions, JsError> {
    let Some(options) = options.filter(|value| !value.is_undefined()) else {
        return Ok(DifferenceOptions::default());
    };
    if !vm.is_object_like(options) {
        return Err(vm.type_error(p, "Invalid options".into()));
    }
    let largest_unit = read_string_option(vm, p, options, "largestUnit")?;
    let increment = read_number_option(vm, p, options, "roundingIncrement")?;
    let rounding_mode = read_string_option(vm, p, options, "roundingMode")?;
    let smallest_unit = read_string_option(vm, p, options, "smallestUnit")?;
    Ok(DifferenceOptions {
        largest_unit,
        increment,
        rounding_mode,
        smallest_unit,
    })
}

/// GetOption of a String: `options[name]` converted by ToString, `None` where undefined.
pub(super) fn read_string_option(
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

fn read_number_option(
    vm: &mut Vm,
    p: &ResidualProgram,
    options: Value,
    name: &str,
) -> Result<Option<f64>, JsError> {
    let value = read_option(vm, p, options, name)?;
    if value.is_undefined() {
        Ok(None)
    } else {
        vm.to_number(p, value).map(|number| Some(number.trunc()))
    }
}

/// `options[name]`.
pub(super) fn read_option(
    vm: &mut Vm,
    p: &ResidualProgram,
    options: Value,
    name: &str,
) -> Result<Value, JsError> {
    let key = vm.intern_atom(name);
    vm.get_property(p, options, key)
}

fn normalize_options(mut options: DifferenceOptions) -> (String, String, f64, String) {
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
        smallest.strip_suffix('s').unwrap_or(&smallest).into(),
        largest.strip_suffix('s').unwrap_or(&largest).into(),
        options.increment.unwrap_or(1.0),
        options
            .rounding_mode
            .take()
            .unwrap_or_else(|| DEFAULT_ROUNDING_MODE.into()),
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
    mode: &str,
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
    if !ROUNDING_MODES.contains(&mode) {
        return Err(vm.range_error(p, "Invalid roundingMode".into()));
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
