use crate::intl_prelude::*;

use crate::temporal_difference_options::DEFAULT_ROUND_MODE;
use crate::option_read::{get_option, read_number_option, read_string_option};
use quench_temporal::{OptionEnum, RoundingMode, TemporalUnit};
use quench_runtime::units::NANOSECONDS_PER_DAY;

#[derive(Clone, Copy)]
pub(super) enum RoundingDomain {
    Instant,
    PlainDateTime,
    PlainTime,
}

pub(super) fn round(
    vm: &mut Vm,
    p: &ResidualProgram,
    this: Value,
    args: &[Value],
) -> Result<Value, JsError> {
    let epoch = vm.temporal_instant_epoch(p, this)?;
    let options = args.first().copied().unwrap_or(Value::UNDEFINED);
    let parsed = read_options(vm, p, options)?;
    let (unit, scale) = parse_unit(
        vm,
        p,
        parsed.smallest_unit.as_deref(),
        RoundingDomain::Instant,
    )?;
    let increment =
        validate_increment(vm, p, parsed.increment, (unit, scale), RoundingDomain::Instant)?;
    let mode = match (epoch < 0, parsed.rounding_mode.unwrap_or(DEFAULT_ROUND_MODE)) {
        (true, RoundingMode::Trunc) => RoundingMode::Floor,
        (true, RoundingMode::Expand) => RoundingMode::Ceil,
        (true, RoundingMode::HalfExpand) => RoundingMode::HalfCeil,
        (_, mode) => mode,
    };
    let rounded = quench_temporal::round_temporal_nanoseconds(epoch, scale * increment, mode)
        * scale
        * increment;
    let constructor = vm.temporal_intrinsic(p, "Instant")?;
    vm.make_temporal_instant(p, rounded, constructor)
}

pub(super) struct RoundOptions {
    pub(super) increment: Option<f64>,
    pub(super) rounding_mode: Option<RoundingMode>,
    pub(super) smallest_unit: Option<String>,
}

pub(super) fn read_options(
    vm: &mut Vm,
    p: &ResidualProgram,
    options: Value,
) -> Result<RoundOptions, JsError> {
    if vm.is_string(options) {
        return Ok(RoundOptions {
            increment: None,
            rounding_mode: None,
            smallest_unit: Some(vm.to_string(p, options)?),
        });
    }
    if options.is_undefined() || options.is_null() || !vm.is_object_like(options) {
        return Err(vm.type_error(p, "Invalid options".into()));
    }
    let increment = read_number_option(vm, p, options, "roundingIncrement")?;
    let rounding_mode = get_option(vm, p, options, "roundingMode")?;
    let smallest_unit = read_string_option(vm, p, options, "smallestUnit")?;
    Ok(RoundOptions {
        increment,
        rounding_mode,
        smallest_unit,
    })
}

pub(super) fn parse_unit(
    vm: &mut Vm,
    p: &ResidualProgram,
    unit: Option<&str>,
    domain: RoundingDomain,
) -> Result<(TemporalUnit, i128), JsError> {
    let unit = unit.ok_or_else(|| vm.range_error(p, "Missing smallestUnit".into()))?;
    TemporalUnit::from_spelling(unit)
        .filter(|unit| *unit >= TemporalUnit::Day)
        .and_then(|unit| Some((unit, unit.nanoseconds()?)))
        .filter(|(unit, _)| {
            *unit != TemporalUnit::Day || matches!(domain, RoundingDomain::PlainDateTime)
        })
        .ok_or_else(|| vm.range_error(p, "Invalid smallestUnit".into()))
}

fn increment_limit(
    vm: &mut Vm,
    p: &ResidualProgram,
    (unit, scale): (TemporalUnit, i128),
    domain: RoundingDomain,
) -> Result<f64, JsError> {
    match domain {
        RoundingDomain::Instant => Ok((NANOSECONDS_PER_DAY / scale) as f64),
        RoundingDomain::PlainDateTime | RoundingDomain::PlainTime => unit
            .increment_limit()
            .map(|limit| limit as f64)
            .ok_or_else(|| vm.range_error(p, "Invalid rounding unit".into())),
    }
}

pub(super) fn validate_increment(
    vm: &mut Vm,
    p: &ResidualProgram,
    increment: Option<f64>,
    (unit, scale): (TemporalUnit, i128),
    domain: RoundingDomain,
) -> Result<i128, JsError> {
    let increment = increment.unwrap_or(1.0);
    let limit = increment_limit(vm, p, (unit, scale), domain)?;
    let increment = increment.trunc();
    let exclusive = !matches!(domain, RoundingDomain::Instant)
        && unit != TemporalUnit::Day
        && increment >= limit;
    if !increment.is_finite()
        || increment < 1.0
        || increment > limit
        || exclusive
        || limit % increment != 0.0
    {
        return Err(vm.range_error(p, "Invalid roundingIncrement".into()));
    }
    Ok(increment as i128)
}
