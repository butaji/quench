use super::*;
use crate::temporal_date_arithmetic::{
    DURATION_HOURS_FIELD, DURATION_RECORD_FIELDS, TIME_UNIT_NANOSECOND_SCALES,
};

struct PlainTimeDifferenceOptions {
    largest_unit: String,
    smallest_unit: String,
    increment: f64,
    rounding_mode: String,
}

#[quench_macros::ext(TemporalPlainTimeDifferenceVm)]
impl Vm {
    pub(super) fn temporal_plain_time_difference(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let other = argument_at(args, 0);
        if other.is_undefined() {
            return Err(self.type_error(p, "Invalid PlainTime".into()));
        }
        let receiver_time = crate::temporal_plain_date_time_conversion::to_time(self, p, this)?;
        let other_time = crate::temporal_plain_date_time_conversion::to_time(self, p, other)?;
        let direction = if native == Native::TemporalPlainTimeSince {
            -1_i128
        } else {
            1_i128
        };
        let delta = (time_of_day_nanos(other_time) - time_of_day_nanos(receiver_time)) * direction;
        let options = self.temporal_plain_time_difference_options(p, argument_at(args, 1))?;
        let (largest_unit, largest_scale) = self.plain_time_unit(p, &options.largest_unit)?;
        let (smallest_unit, smallest_scale) = self.plain_time_unit(p, &options.smallest_unit)?;
        if largest_unit == "day" || smallest_unit == "day" || largest_scale < smallest_scale {
            return Err(self.range_error(p, "Invalid time unit relationship".into()));
        }
        self.round_plain_time_difference(p, delta, &options, (largest_scale, smallest_scale))
    }

    /// Rounds a PlainTime difference of `delta` nanoseconds to its smallest unit, as a duration.
    fn round_plain_time_difference(
        &mut self,
        p: &ResidualProgram,
        delta: i128,
        options: &PlainTimeDifferenceOptions,
        (largest_scale, smallest_scale): (i128, i128),
    ) -> Result<Value, JsError> {
        let increment = crate::temporal_instant_round::validate_increment(
            self,
            p,
            Some(options.increment),
            smallest_scale,
            crate::temporal_instant_round::RoundingDomain::PlainTime,
        )?;
        let rounding_mode =
            crate::temporal_instant_round::validate_mode(self, p, Some(&options.rounding_mode))?;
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
    ) -> Result<(&'static str, i128), JsError> {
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

    fn temporal_plain_time_difference_options(
        &mut self,
        p: &ResidualProgram,
        options: Value,
    ) -> Result<PlainTimeDifferenceOptions, JsError> {
        let mut largest_unit = DEFAULT_DIFFERENCE_LARGEST_UNIT.to_owned();
        let mut smallest_unit = DEFAULT_DIFFERENCE_SMALLEST_UNIT.to_owned();
        let mut increment = 1.0;
        let mut rounding_mode = DEFAULT_DIFFERENCE_ROUNDING_MODE.to_owned();
        if !options.is_undefined() {
            if !self.is_object_like(options) {
                return Err(self.type_error(p, "Invalid options".into()));
            }
            if let Some(unit) = self.read_string_option(p, options, "largestUnit")? {
                largest_unit = unit;
            }
            let increment_atom = self.intern_atom("roundingIncrement");
            let increment_value = self.get_property(p, options, increment_atom)?;
            if !increment_value.is_undefined() {
                increment = self.to_number(p, increment_value)?;
            }
            if let Some(mode) = self.read_string_option(p, options, "roundingMode")? {
                rounding_mode = mode;
            }
            if let Some(unit) = self.read_string_option(p, options, "smallestUnit")? {
                smallest_unit = unit;
            }
        }
        if largest_unit == "auto" {
            DEFAULT_DIFFERENCE_LARGEST_UNIT.clone_into(&mut largest_unit);
        }
        Ok(PlainTimeDifferenceOptions {
            largest_unit: strip_unit_plural(largest_unit),
            smallest_unit: strip_unit_plural(smallest_unit),
            increment,
            rounding_mode,
        })
    }
}

fn strip_unit_plural(unit: String) -> String {
    unit.strip_suffix('s').unwrap_or(&unit).to_owned()
}
