use quench_temporal::DifferenceDirection;
use super::*;
use crate::temporal_difference_options::DEFAULT_ROUNDING_MODE;

/// The unit span a calendar rounding reads: largest and smallest unit, increment, mode, and
/// whether the smallest unit was written.
type CalendarUnitSpan<'a> = (usize, usize, i128, &'a str, bool);

#[quench_macros::ext(TemporalDurationRoundRelativeVm)]
impl Vm {
    pub(super) fn temporal_duration_round_relative_date(
        &mut self,
        p: &ResidualProgram,
        fields: [f64; TEMPORAL_DURATION_FIELDS],
        largest: usize,
        smallest: usize,
        increment: i128,
        mode: RoundingMode,
        relative_date: TemporalRelativeDate,
        explicit_smallest_unit: bool,
    ) -> Result<Value, JsError> {
        if let Some(value) = self.round_zoned_relative(
            p,
            &fields,
            largest,
            smallest,
            increment,
            mode,
            &relative_date,
        )? {
            return Ok(value);
        }
        self.round_calendar_fields(
            p,
            &fields,
            (largest, smallest, increment, mode, explicit_smallest_unit),
            relative_date,
        )
    }

    fn round_calendar_fields(
        &mut self,
        p: &ResidualProgram,
        fields: &[f64; TEMPORAL_DURATION_FIELDS],
        (largest, smallest, increment, mode, explicit_smallest_unit): (
            usize,
            usize,
            i128,
            RoundingMode,
            bool,
        ),
        relative_date: TemporalRelativeDate,
    ) -> Result<Value, JsError> {
        let zoned_duration_nanoseconds = self.zoned_total_nanoseconds(p, &relative_date, fields)?;
        let relative = relative_date.iso_date;
        let fields_i128 = fields.map(|value| value as i128);
        if explicit_smallest_unit && smallest <= DURATION_MONTHS_FIELD {
            return self.round_calendar_months(
                p,
                relative,
                fields_i128,
                (largest, smallest, increment, mode),
            );
        }
        self.round_calendar_target_fields(
            p,
            relative,
            fields_i128,
            zoned_duration_nanoseconds,
            (largest, smallest, increment, mode, explicit_smallest_unit),
        )
    }

    /// The calendar target and remainder of a relative duration, balanced into hours or into calendar fields.
    fn round_calendar_target_fields(
        &mut self,
        p: &ResidualProgram,
        relative: crate::temporal_date::IsoDate,
        fields_i128: [i128; TEMPORAL_DURATION_FIELDS],
        zoned_duration_nanoseconds: Option<i128>,
        (largest, smallest, increment, mode, explicit_smallest_unit): CalendarUnitSpan<'_>,
    ) -> Result<Value, JsError> {
        let (target, time_remainder) = if explicit_smallest_unit {
            self.round_calendar_span(p, relative, fields_i128, smallest, increment, mode)?
        } else {
            self.round_calendar_days(p, relative, fields_i128)?
        };
        if largest >= DURATION_HOURS_FIELD {
            return self.round_time_balance(
                p,
                zoned_duration_nanoseconds,
                relative,
                fields_i128,
                (largest, smallest, increment, mode),
            );
        }
        self.round_calendar_difference(
            p,
            CalendarRound {
                start: relative,
                target,
                largest,
                smallest,
                explicit_smallest_unit,
                time_remainder,
                increment,
                mode,
            },
        )
    }

    /// The zoned total of a relative duration, when the relative date is zoned.
    fn zoned_total_nanoseconds(
        &mut self,
        p: &ResidualProgram,
        relative: &TemporalRelativeDate,
        fields: &[f64; TEMPORAL_DURATION_FIELDS],
    ) -> Result<Option<i128>, JsError> {
        if relative.zoned.is_none() {
            return Ok(None);
        }
        self.relative_duration_nanoseconds(p, relative, fields)
            .map(Some)
    }

    fn round_calendar_months(
        &mut self,
        p: &ResidualProgram,
        relative: crate::temporal_date::IsoDate,
        fields_i128: [i128; TEMPORAL_DURATION_FIELDS],
        (largest, smallest, increment, mode): (usize, usize, i128, RoundingMode),
    ) -> Result<Value, JsError> {
        let total = quench_temporal::total_duration(relative, fields_i128, TemporalUnit::VARIANTS[smallest])
            .ok_or_else(|| self.range_error(p, "Invalid relativeTo".into()))?;
        let rounded_units =
            round_duration_number(total / increment as f64, mode) * increment as f64;
        let months = if smallest == DURATION_YEARS_FIELD {
            (rounded_units * f64::from(crate::temporal_date::ISO_MONTHS_PER_YEAR)) as i128
        } else {
            rounded_units as i128
        };
        crate::temporal_date::shift_iso_months(relative.into(), months)
            .ok_or_else(|| self.range_error(p, "Invalid relativeTo".into()))?;
        let mut result = [0.0; TEMPORAL_DURATION_FIELDS];
        if largest == DURATION_YEARS_FIELD {
            result[DURATION_YEARS_FIELD] =
                (months / i128::from(crate::temporal_date::ISO_MONTHS_PER_YEAR)) as f64;
            result[DURATION_MONTHS_FIELD] =
                (months % i128::from(crate::temporal_date::ISO_MONTHS_PER_YEAR)) as f64;
        } else {
            result[smallest] = rounded_units;
        }
        self.validate_duration_fields(p, &result)?;
        self.make_temporal_duration(p, result)
    }

    /// The target date of a duration counted in whole days, with the time left over.
    fn round_calendar_days(
        &mut self,
        p: &ResidualProgram,
        relative: crate::temporal_date::IsoDate,
        fields_i128: [i128; TEMPORAL_DURATION_FIELDS],
    ) -> Result<(crate::temporal_date::IsoDate, i128), JsError> {
        let total = quench_temporal::relative_duration_nanoseconds(relative, fields_i128)
            .ok_or_else(|| self.range_error(p, "Invalid relativeTo".into()))?;
        let target = self.shift_by_whole_days(
            p,
            relative,
            total / crate::temporal_date_arithmetic::NANOS_PER_DAY,
        )?;
        Ok((
            target,
            total % crate::temporal_date_arithmetic::NANOS_PER_DAY,
        ))
    }

    /// The target date and remainder of a duration rounded to a week or finer unit.
    fn round_calendar_span(
        &mut self,
        p: &ResidualProgram,
        relative: crate::temporal_date::IsoDate,
        fields_i128: [i128; TEMPORAL_DURATION_FIELDS],
        smallest: usize,
        increment: i128,
        mode: RoundingMode,
    ) -> Result<(crate::temporal_date::IsoDate, i128), JsError> {
        let total = quench_temporal::relative_duration_nanoseconds(relative, fields_i128)
            .ok_or_else(|| self.range_error(p, "Invalid relativeTo".into()))?;
        let (rounded, whole_days) = if smallest == DURATION_WEEKS_FIELD {
            (
                total,
                total / crate::temporal_date_arithmetic::NANOS_PER_DAY,
            )
        } else {
            let quantum =
                self.checked_quantum(p, duration_round_unit_nanoseconds(smallest), increment)?;
            let rounded = self.round_to_quantum(p, total, quantum, mode)?;
            (
                rounded,
                rounded / crate::temporal_date_arithmetic::NANOS_PER_DAY,
            )
        };
        let target = self.shift_by_whole_days(p, relative, whole_days)?;
        Ok((
            target,
            rounded % crate::temporal_date_arithmetic::NANOS_PER_DAY,
        ))
    }

    fn round_time_balance(
        &mut self,
        p: &ResidualProgram,
        zoned_duration_nanoseconds: Option<i128>,
        relative: crate::temporal_date::IsoDate,
        fields_i128: [i128; TEMPORAL_DURATION_FIELDS],
        (largest, smallest, increment, mode): (usize, usize, i128, RoundingMode),
    ) -> Result<Value, JsError> {
        let total = zoned_duration_nanoseconds
            .or_else(|| quench_temporal::relative_duration_nanoseconds(relative, fields_i128))
            .ok_or_else(|| self.range_error(p, "Invalid relativeTo".into()))?;
        let quantum =
            self.checked_quantum(p, duration_round_unit_nanoseconds(smallest), increment)?;
        let rounded = self.round_to_quantum(p, total, quantum, mode)?;
        let mut result = [0.0; TEMPORAL_DURATION_FIELDS];
        balance_duration_time_units(rounded, largest, &mut result);
        normalize_zero_fields(&mut result);
        self.validate_duration_fields(p, &result)?;
        self.make_temporal_duration(p, result)
    }

    fn round_calendar_difference(
        &mut self,
        p: &ResidualProgram,
        round: CalendarRound<'_>,
    ) -> Result<Value, JsError> {
        let CalendarRound {
            start: relative,
            target,
            largest,
            smallest,
            explicit_smallest_unit,
            time_remainder,
            increment,
            mode,
        } = round;
        let mut result = self.calendar_date_difference_fields(p, &relative, &target, largest)?;
        if explicit_smallest_unit && smallest == DURATION_WEEKS_FIELD {
            let weeks = self.rounded_weeks(
                p,
                relative,
                target,
                &result,
                (time_remainder, smallest, increment, mode),
            )?;
            result[DURATION_WEEKS_FIELD] = weeks;
            result[DURATION_DAYS_FIELD] = 0.0;
        } else if time_remainder != 0 {
            balance_duration_time_units_into(time_remainder, &mut result);
        }
        self.validate_duration_fields(p, &result)?;
        self.make_temporal_duration(p, result)
    }

    /// The fields of the calendar difference from `relative` to `target`, in the largest unit.
    fn calendar_date_difference_fields(
        &mut self,
        p: &ResidualProgram,
        relative: &crate::temporal_date::IsoDate,
        target: &crate::temporal_date::IsoDate,
        largest: usize,
    ) -> Result<[f64; TEMPORAL_DURATION_FIELDS], JsError> {
        let constructor = self.temporal_plain_date_constructor(p)?;
        let start =
            self.plain_date_value(p, constructor, relative.year, relative.month, relative.day)?;
        let end = self.plain_date_value(p, constructor, target.year, target.month, target.day)?;
        let internal_options = self.plain_difference_options(largest)?;
        let date_difference = self.temporal_plain_date_difference(
            p,
            DifferenceDirection::Until,
            start,
            &[end, internal_options],
        )?;
        self.duration_fields(p, date_difference)
    }

    /// A PlainDate value built from its year, month and day.
    fn plain_date_value(
        &mut self,
        p: &ResidualProgram,
        constructor: Value,
        year: impl Into<f64>,
        month: impl Into<f64>,
        day: impl Into<f64>,
    ) -> Result<Value, JsError> {
        let args = [year.into(), month.into(), day.into()].map(Value::number);
        self.temporal_plain_date_construct(p, &args, constructor)
    }

    /// The rounded weeks left once the years and months of `result` are applied to the start date.
    fn rounded_weeks(
        &mut self,
        p: &ResidualProgram,
        relative: crate::temporal_date::IsoDate,
        target: crate::temporal_date::IsoDate,
        result: &[f64; TEMPORAL_DURATION_FIELDS],
        (time_remainder, smallest, increment, mode): (i128, usize, i128, RoundingMode),
    ) -> Result<f64, JsError> {
        let months = i128::from(result[DURATION_YEARS_FIELD] as i64)
            * i128::from(crate::temporal_date::ISO_MONTHS_PER_YEAR)
            + i128::from(result[DURATION_MONTHS_FIELD] as i64);
        let cursor = crate::temporal_date::shift_iso_months(relative.into(), months)
            .ok_or_else(|| self.range_error(p, "Invalid relativeTo".into()))?;
        let remainder_days = i128::from(crate::temporal_date::days_from_iso_date(target))
            - i128::from(crate::temporal_date::days_from_iso_date(cursor));
        let remainder = remainder_days
            .checked_mul(crate::temporal_date_arithmetic::NANOS_PER_DAY)
            .and_then(|days| days.checked_add(time_remainder))
            .ok_or_else(|| self.range_error(p, "Duration is out of range".into()))?;
        let quantum =
            self.checked_quantum(p, duration_round_unit_nanoseconds(smallest), increment)?;
        let rounded_weeks = quench_temporal::round_temporal_nanoseconds(remainder, quantum, mode)
            .checked_mul(increment)
            .ok_or_else(|| self.range_error(p, "Duration is out of range".into()))?;
        Ok(rounded_weeks as f64)
    }

    /// Moves a date by a whole number of days.
    fn shift_by_whole_days(
        &mut self,
        p: &ResidualProgram,
        relative: crate::temporal_date::IsoDate,
        whole_days: i128,
    ) -> Result<crate::temporal_date::IsoDate, JsError> {
        let days = i64::try_from(whole_days)
            .map_err(|_| self.range_error(p, "Invalid relativeTo".into()))?;
        crate::temporal_date::shift_iso_days(relative.into(), days)
            .ok_or_else(|| self.range_error(p, "Invalid relativeTo".into()))
    }

    /// The options of the internal `until` that counts the calendar difference.
    fn plain_difference_options(&mut self, largest: usize) -> Result<Value, JsError> {
        let internal_options = self.object();
        for (name, value) in [
            ("largestUnit", DURATION_FIELDS[largest]),
            ("smallestUnit", "day"),
            ("roundingMode", DEFAULT_ROUNDING_MODE.name()),
        ] {
            let atom = self.intern_atom(name);
            let value = self.allocate_string(value.into());
            self.set_property(internal_options, atom, value)?;
        }
        Ok(internal_options)
    }

    /// The unit quantum scaled by a rounding increment.
    fn checked_quantum(
        &mut self,
        p: &ResidualProgram,
        unit_quantum: i128,
        increment: i128,
    ) -> Result<i128, JsError> {
        unit_quantum
            .checked_mul(increment)
            .ok_or_else(|| self.range_error(p, "Invalid roundingIncrement".into()))
    }

    /// The value rounded to a multiple of `quantum`.
    fn round_to_quantum(
        &mut self,
        p: &ResidualProgram,
        value: i128,
        quantum: i128,
        mode: RoundingMode,
    ) -> Result<i128, JsError> {
        quench_temporal::round_temporal_nanoseconds(value, quantum, mode)
            .checked_mul(quantum)
            .ok_or_else(|| self.range_error(p, "Duration is out of range".into()))
    }
}

/// The inputs of the calendar difference that ends a calendar rounding.
struct CalendarRound<'a> {
    start: crate::temporal_date::IsoDate,
    target: crate::temporal_date::IsoDate,
    largest: usize,
    smallest: usize,
    explicit_smallest_unit: bool,
    time_remainder: i128,
    increment: i128,
    mode: &'a str,
}
