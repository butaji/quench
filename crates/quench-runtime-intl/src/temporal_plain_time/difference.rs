use quench_temporal::DifferenceDirection;
use super::*;
use crate::temporal_date_arithmetic::{
    DURATION_HOURS_FIELD, DURATION_RECORD_FIELDS, TIME_UNIT_NANOSECOND_SCALES, join_time_nanos,
};
use crate::temporal_difference_options::{DEFAULT_ROUNDING_MODE, DifferenceOptionValues, read_difference_option_values, strip_unit_plural};
use quench_temporal::TemporalUnit;

#[quench_macros::ext(TemporalPlainTimeDifferenceVm)]
impl Vm {
    pub(super) fn temporal_plain_time_difference(
        &mut self,
        p: &ResidualProgram,
        direction: DifferenceDirection,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let other = argument_at(args, 0);
        if other.is_undefined() {
            return Err(self.type_error(p, "Invalid PlainTime".into()));
        }
        let receiver_time = crate::temporal_plain_date_time_conversion::to_time(self, p, this)?;
        let other_time = crate::temporal_plain_date_time_conversion::to_time(self, p, other)?;
        let delta = (join_time_nanos(other_time) - join_time_nanos(receiver_time))
            * direction.sign();
        let options = read_difference_option_values(self, p, argument_at(args, 1))?;
        let (largest_unit, largest_scale) =
            self.plain_time_unit(p, &plain_time_largest_unit(&options))?;
        let (smallest_unit, smallest_scale) =
            self.plain_time_unit(p, &plain_time_smallest_unit(&options))?;
        if largest_unit == TemporalUnit::Day
            || smallest_unit == TemporalUnit::Day
            || largest_scale < smallest_scale
        {
            return Err(self.range_error(p, "Invalid time unit relationship".into()));
        }
        self.round_plain_time_difference(
            p,
            delta,
            &options,
            (largest_scale, (smallest_unit, smallest_scale)),
        )
    }

    /// Rounds a PlainTime difference of `delta` nanoseconds to its smallest unit, as a duration.
    fn round_plain_time_difference(
        &mut self,
        p: &ResidualProgram,
        delta: i128,
        options: &DifferenceOptionValues,
        (largest_scale, (smallest_unit, smallest_scale)): (i128, (TemporalUnit, i128)),
    ) -> Result<Value, JsError> {
        let increment = crate::temporal_instant_round::validate_increment(
            self,
            p,
            options.increment,
            (smallest_unit, smallest_scale),
            crate::temporal_instant_round::RoundingDomain::PlainTime,
        )?;
        let rounding_mode = options.rounding_mode.unwrap_or(DEFAULT_ROUNDING_MODE);
        let quantum = smallest_scale * increment;
        let rounded =
            quench_temporal::round_temporal_nanoseconds(delta, quantum, rounding_mode) * quantum;
        let duration =
            self.plain_time_duration_fields(p, rounded, largest_scale, smallest_scale)?;
        self.make_temporal_duration(p, duration)
    }

    fn plain_time_unit(
        &mut self,
        p: &ResidualProgram,
        unit: &str,
    ) -> Result<(TemporalUnit, i128), JsError> {
        crate::temporal_instant_round::parse_unit(
            self,
            p,
            Some(unit),
            crate::temporal_instant_round::RoundingDomain::PlainTime,
        )
    }

    /// The duration fields of `rounded` nanoseconds, from the largest unit through the smallest.
    fn plain_time_duration_fields(
        &mut self,
        p: &ResidualProgram,
        rounded: i128,
        largest_scale: i128,
        smallest_scale: i128,
    ) -> Result<[f64; DURATION_RECORD_FIELDS], JsError> {
        let units = TIME_UNIT_NANOSECOND_SCALES;
        let largest_index = units
            .iter()
            .position(|scale| *scale == largest_scale)
            .ok_or_else(|| self.range_error(p, "Invalid largestUnit".into()))?;
        let smallest_index = units
            .iter()
            .position(|scale| *scale == smallest_scale)
            .ok_or_else(|| self.range_error(p, "Invalid smallestUnit".into()))?;
        let mut duration = [0.0; DURATION_RECORD_FIELDS];
        let mut remainder = rounded;
        for (index, scale) in units
            .into_iter()
            .enumerate()
            .skip(largest_index)
            .take(smallest_index - largest_index + 1)
        {
            duration[DURATION_HOURS_FIELD + index] = (remainder / scale) as f64;
            remainder %= scale;
        }
        Ok(duration)
    }
}

/// The largest unit of a PlainTime difference: `hour` when absent or `auto`.
fn plain_time_largest_unit(options: &DifferenceOptionValues) -> String {
    match options.largest_unit.as_deref() {
        None | Some("auto") => DEFAULT_DIFFERENCE_LARGEST_UNIT.to_owned(),
        Some(unit) => strip_unit_plural(unit).to_owned(),
    }
}

/// The smallest unit of a PlainTime difference: `nanosecond` when absent.
fn plain_time_smallest_unit(options: &DifferenceOptionValues) -> String {
    strip_unit_plural(
        options
            .smallest_unit
            .as_deref()
            .unwrap_or(DEFAULT_DIFFERENCE_SMALLEST_UNIT),
    )
    .to_owned()
}
