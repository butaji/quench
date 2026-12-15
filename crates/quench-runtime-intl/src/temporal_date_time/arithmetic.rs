use quench_temporal::Arithmetic;
use super::*;
use crate::temporal_date_arithmetic::DURATION_RECORD_FIELDS;
use crate::temporal_difference_options::DEFAULT_ROUND_MODE;
use quench_temporal::Overflow;

#[quench_macros::ext(TemporalDateTimeArithmeticVm)]
impl Vm {
    pub(super) fn temporal_plain_date_time_arithmetic(
        &mut self,
        p: &ResidualProgram,
        operation: Arithmetic,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let mut duration =
            self.duration_record(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
        match operation {
            Arithmetic::Add => {}
            Arithmetic::Subtract => duration.iter_mut().for_each(|field| *field = -*field),
        }
        self.validate_duration_fields(p, &duration)?;
        let overflow =
            self.plain_date_overflow(p, args.get(1).copied().unwrap_or(Value::UNDEFINED))?;
        let (date, time, calendar) = self.temporal_plain_date_time_slots(p, this)?;
        let (days, remainder) = self.date_time_duration_carry(p, time, &duration)?;
        let date = self.add_date_time_duration(p, date, &duration, days, calendar, overflow)?;
        let time = self.date_time_time_from_nanoseconds(p, remainder)?;
        let constructor = self.temporal_plain_date_time_constructor(p)?;
        self.make_plain_date_time(
            p,
            constructor,
            date.year,
            date.month,
            date.day,
            calendar,
            time,
        )
    }

    pub(super) fn temporal_plain_date_time_round(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let (date, time, calendar) = self.temporal_plain_date_time_slots(p, this)?;
        let rounded = self.rounded_date_time_nanoseconds(p, time, args)?;
        let carry = rounded.div_euclid(crate::temporal_date_arithmetic::NANOS_PER_DAY);
        let remainder = rounded.rem_euclid(crate::temporal_date_arithmetic::NANOS_PER_DAY);
        let days = i64::try_from(carry)
            .map_err(|_| self.range_error(p, "Invalid PlainDateTime".into()))?;
        let date = crate::temporal_date::shift_iso_days(date, days)
            .ok_or_else(|| self.range_error(p, "Invalid PlainDateTime".into()))?;
        let time = self.date_time_time_from_nanoseconds(p, remainder)?;
        let constructor = self.temporal_plain_date_time_constructor(p)?;
        self.make_plain_date_time(
            p,
            constructor,
            date.year,
            date.month,
            date.day,
            calendar,
            time,
        )
    }

    /// The nanoseconds since midnight of a PlainDateTime rounded by its `round` options.
    fn rounded_date_time_nanoseconds(
        &mut self,
        p: &ResidualProgram,
        time: [u32; TIME_COMPONENT_COUNT],
        args: &[Value],
    ) -> Result<i128, JsError> {
        let options = args.first().copied().unwrap_or(Value::UNDEFINED);
        let parsed = crate::temporal_instant_round::read_options(self, p, options)?;
        let (_, scale) = crate::temporal_instant_round::parse_unit(
            self,
            p,
            parsed.smallest_unit.as_deref(),
            crate::temporal_instant_round::RoundingDomain::PlainDateTime,
        )?;
        let increment = crate::temporal_instant_round::validate_increment(
            self,
            p,
            parsed.increment,
            scale,
            crate::temporal_instant_round::RoundingDomain::PlainDateTime,
        )?;
        let mode = parsed.rounding_mode.unwrap_or(DEFAULT_ROUND_MODE);
        let quantum = scale * increment;
        Ok(
            quench_temporal::round_temporal_nanoseconds(date_time_nanoseconds(time), quantum, mode)
                * quantum,
        )
    }

    /// The days a duration's time part carries into its date, and the time left over.
    fn date_time_duration_carry(
        &mut self,
        p: &ResidualProgram,
        time: [u32; TIME_COMPONENT_COUNT],
        duration: &[f64; DURATION_RECORD_FIELDS],
    ) -> Result<(i64, i128), JsError> {
        let duration_time_nanos = duration[crate::temporal_date_arithmetic::DURATION_HOURS_FIELD..]
            .iter()
            .zip(crate::temporal_date_arithmetic::TIME_UNIT_NANOSECOND_SCALES)
            .map(|(value, scale)| *value as i128 * scale)
            .sum::<i128>();
        let time_nanos = date_time_nanoseconds(time) + duration_time_nanos;
        let carry_days = time_nanos.div_euclid(crate::temporal_date_arithmetic::NANOS_PER_DAY);
        let remainder = time_nanos.rem_euclid(crate::temporal_date_arithmetic::NANOS_PER_DAY);
        let days = i64::try_from(
            duration[crate::temporal_date_arithmetic::DURATION_DAYS_FIELD] as i128 + carry_days,
        )
        .map_err(|_| self.range_error(p, "Invalid PlainDateTime".into()))?;
        Ok((days, remainder))
    }

    /// Adds the calendar part of a duration, with `days` already carried from its time part.
    fn add_date_time_duration(
        &mut self,
        p: &ResidualProgram,
        date: IsoDate,
        duration: &[f64; DURATION_RECORD_FIELDS],
        days: i64,
        calendar: CalendarId,
        overflow: Overflow,
    ) -> Result<IsoDate, JsError> {
        quench_intl::calendar_date_add(
            (date.year, date.month, date.day),
            (
                duration[crate::temporal_date_arithmetic::DURATION_YEARS_FIELD] as i64,
                duration[crate::temporal_date_arithmetic::DURATION_MONTHS_FIELD] as i64,
                duration[crate::temporal_date_arithmetic::DURATION_WEEKS_FIELD] as i64,
                days,
            ),
            calendar,
            overflow,
        )
        .map(|(year, month, day)| IsoDate { year, month, day })
        .ok_or_else(|| self.range_error(p, "Invalid PlainDateTime".into()))
    }

    /// Splits nanoseconds since midnight into time fields, largest unit first.
    fn date_time_time_from_nanoseconds(
        &mut self,
        p: &ResidualProgram,
        nanoseconds: i128,
    ) -> Result<[i32; TIME_COMPONENT_COUNT], JsError> {
        let mut time = [0_i32; TIME_COMPONENT_COUNT];
        let mut remainder = nanoseconds;
        for (index, scale) in crate::temporal_date_arithmetic::TIME_UNIT_NANOSECOND_SCALES
            .into_iter()
            .enumerate()
        {
            time[index] = i32::try_from(remainder / scale)
                .map_err(|_| self.range_error(p, "Invalid PlainDateTime time".into()))?;
            remainder %= scale;
        }
        Ok(time)
    }
}

/// The nanoseconds since midnight of a PlainDateTime's time fields.
fn date_time_nanoseconds(time: [u32; TIME_COMPONENT_COUNT]) -> i128 {
    time.iter()
        .zip(crate::temporal_date_arithmetic::TIME_UNIT_NANOSECOND_SCALES)
        .map(|(value, scale)| i128::from(*value) * scale)
        .sum::<i128>()
}
