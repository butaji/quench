use super::*;

#[quench_macros::ext(TemporalDurationRoundZonedVm)]
impl Vm {
    pub(super) fn round_zoned_relative(
        &mut self,
        p: &ResidualProgram,
        fields: &[f64; TEMPORAL_DURATION_FIELDS],
        largest: usize,
        smallest: usize,
        increment: i128,
        mode: RoundingMode,
        relative: &TemporalRelativeDate,
    ) -> Result<Option<Value>, JsError> {
        if relative.zoned.is_none() {
            return Ok(None);
        }
        if largest == DURATION_DAYS_FIELD && smallest == DURATION_DAYS_FIELD {
            return self
                .round_zoned_whole_days(p, fields, increment, mode, relative)
                .map(Some);
        }
        if smallest == DURATION_MONTHS_FIELD {
            return self
                .round_zoned_months(p, fields, largest, increment, mode, relative)
                .map(Some);
        }
        if let Some(value) =
            self.round_zoned_date_fields(p, fields, largest, smallest, increment, mode, relative)?
        {
            return Ok(Some(value));
        }
        if largest == DURATION_DAYS_FIELD {
            return self
                .round_zoned_day_balance(p, fields, smallest, increment, mode, relative)
                .map(Some);
        }
        self.round_zoned_time_only(p, fields, largest, smallest, increment, mode, relative)
    }

    /// Rounds a zoned duration of time units alone into whole days; date fields leave it unrounded.
    fn round_zoned_time_only(
        &mut self,
        p: &ResidualProgram,
        fields: &[f64; TEMPORAL_DURATION_FIELDS],
        largest: usize,
        smallest: usize,
        increment: i128,
        mode: RoundingMode,
        relative: &TemporalRelativeDate,
    ) -> Result<Option<Value>, JsError> {
        let time_only = fields[..=DURATION_DAYS_FIELD]
            .iter()
            .all(|value| *value == 0.0);
        if largest < DURATION_DAYS_FIELD && smallest >= DURATION_HOURS_FIELD && time_only {
            return self
                .temporal_duration_round_zoned_time_as_days(
                    p, fields, largest, smallest, increment, mode, relative,
                )
                .map(Some);
        }
        Ok(None)
    }

    /// Rounds a zoned duration whose only unit is days, by the zoned day length.
    pub(super) fn round_zoned_whole_days(
        &mut self,
        p: &ResidualProgram,
        fields: &[f64; TEMPORAL_DURATION_FIELDS],
        increment: i128,
        mode: RoundingMode,
        relative: &TemporalRelativeDate,
    ) -> Result<Value, JsError> {
        let (days, _, _) = self.zoned_relative_day_balance(p, relative, fields)?;
        let actual = self.relative_duration_nanoseconds(p, relative, fields)?;
        if actual == 0 {
            return self.make_temporal_duration(p, [0.0; TEMPORAL_DURATION_FIELDS]);
        }
        let toward = days / increment * increment;
        let away = toward + actual.signum() * increment;
        let toward_ns =
            self.relative_duration_nanoseconds(p, relative, &day_field_duration(toward))?;
        let away_ns = self.relative_duration_nanoseconds(p, relative, &day_field_duration(away))?;
        let quantum = (away_ns - toward_ns).abs();
        let scaled = (toward / increment)
            .checked_mul(quantum)
            .and_then(|base| base.checked_add(actual - toward_ns))
            .ok_or_else(|| self.range_error(p, "Duration is out of range".into()))?;
        let rounded_days = quench_temporal::round_temporal_nanoseconds(scaled, quantum, mode) * increment;
        self.make_temporal_duration(p, day_field_duration(rounded_days))
    }

    /// Rounds a zoned duration's months, keeping years apart when the largest unit is a year.
    pub(super) fn round_zoned_months(
        &mut self,
        p: &ResidualProgram,
        fields: &[f64; TEMPORAL_DURATION_FIELDS],
        largest: usize,
        increment: i128,
        mode: RoundingMode,
        relative: &TemporalRelativeDate,
    ) -> Result<Value, JsError> {
        let total = self.zoned_relative_month_total(p, relative, fields)?;
        let rounded = round_duration_number(total / increment as f64, mode) * increment as f64;
        let total_months = rounded as i128;
        let mut result = [0.0; TEMPORAL_DURATION_FIELDS];
        if largest == DURATION_YEARS_FIELD {
            result[DURATION_YEARS_FIELD] =
                (total_months / i128::from(crate::temporal_date::ISO_MONTHS_PER_YEAR)) as f64;
            result[DURATION_MONTHS_FIELD] =
                (total_months % i128::from(crate::temporal_date::ISO_MONTHS_PER_YEAR)) as f64;
        } else {
            result[DURATION_MONTHS_FIELD] = total_months as f64;
        }
        self.validate_duration_fields(p, &result)?;
        self.make_temporal_duration(p, result)
    }

    pub(super) fn round_zoned_date_fields(
        &mut self,
        p: &ResidualProgram,
        fields: &[f64; TEMPORAL_DURATION_FIELDS],
        largest: usize,
        smallest: usize,
        increment: i128,
        mode: RoundingMode,
        relative: &TemporalRelativeDate,
    ) -> Result<Option<Value>, JsError> {
        let Some(zoned) = relative.zoned.as_ref() else {
            return Ok(None);
        };
        if largest > DURATION_DAYS_FIELD
            || !fields[..=DURATION_DAYS_FIELD]
                .iter()
                .any(|value| *value != 0.0)
        {
            return Ok(None);
        }
        let endpoint = self.zoned_field_endpoint(p, fields, zoned)?;
        let actual = self.relative_duration_nanoseconds(p, relative, fields)?;
        let residual = zoned
            .epoch_nanoseconds
            .checked_add(actual)
            .and_then(|target| target.checked_sub(endpoint.epoch_nanoseconds))
            .ok_or_else(|| self.range_error(p, "Invalid relativeTo range".into()))?;
        let day_length = self.zoned_next_day_length(p, endpoint)?;
        let whole_day = crate::temporal_date_arithmetic::NANOS_PER_DAY as u128;
        if day_length == whole_day || residual.unsigned_abs() < whole_day {
            return Ok(None);
        }
        let rounded = self.round_zoned_residual(p, residual, smallest, increment, mode)?;
        let mut result = *fields;
        result[DURATION_HOURS_FIELD..].fill(0.0);
        balance_duration_time_units(rounded, DURATION_HOURS_FIELD, &mut result);
        normalize_zero_fields(&mut result);
        self.validate_duration_fields(p, &result)?;
        Ok(Some(self.make_temporal_duration(p, result)?))
    }

    /// The residual nanoseconds rounded to the quantum of the smallest unit.
    fn round_zoned_residual(
        &mut self,
        p: &ResidualProgram,
        residual: i128,
        smallest: usize,
        increment: i128,
        mode: RoundingMode,
    ) -> Result<i128, JsError> {
        let quantum = self.checked_quantum(p, rounding_unit_quantum(smallest), increment)?;
        quench_temporal::round_temporal_nanoseconds(residual, quantum, mode)
            .checked_mul(quantum)
            .ok_or_else(|| self.range_error(p, "Duration is out of range".into()))
    }

    /// A ZonedDateTime value for a zoned record.
    fn allocate_zoned_record(
        &mut self,
        zoned: &crate::temporal_zoned_date_time::ZonedDateTimeRecord,
    ) -> Value {
        self.allocate_cell(Cell::TemporalZonedDateTime {
            object: Box::new(Self::empty_object(self.proto.object)),
            instant: Box::new(quench_runtime::library_surface::ZonedInstant {
                epoch_nanoseconds: zoned.epoch_nanoseconds,
                time_zone: zoned.time_zone.clone(),
            }),
            calendar: Box::new(zoned.calendar.clone()),
        })
    }

    /// The zoned date-time reached by the date fields of a duration from the zoned start.
    fn zoned_field_endpoint(
        &mut self,
        p: &ResidualProgram,
        fields: &[f64; TEMPORAL_DURATION_FIELDS],
        zoned: &crate::temporal_zoned_date_time::ZonedDateTimeRecord,
    ) -> Result<crate::temporal_zoned_date_time::ZonedDateTimeRecord, JsError> {
        let date_fields: [Value; TEMPORAL_DURATION_FIELDS] = std::array::from_fn(|index| {
            Value::number(if index <= DURATION_DAYS_FIELD {
                fields[index]
            } else {
                0.0
            })
        });
        let date_duration = self.temporal_duration_construct(p, &date_fields)?;
        let start = self.allocate_zoned_record(zoned);
        let endpoint = self.temporal_zoned_date_time_arithmetic(
            p,
            Native::TemporalZonedDateTimeAdd,
            start,
            &[date_duration],
        )?;
        let Some(Cell::TemporalZonedDateTime {
            instant, calendar, ..
        }) = self.heap_reads().get(endpoint)
        else {
            return Err(self.range_error(p, "Invalid relativeTo".into()));
        };
        Ok(crate::temporal_zoned_date_time::ZonedDateTimeRecord {
            epoch_nanoseconds: instant.epoch_nanoseconds,
            time_zone: instant.time_zone.clone(),
            calendar: calendar.to_string(),
        })
    }

    /// The length of the calendar day that begins at the endpoint.
    fn zoned_next_day_length(
        &mut self,
        p: &ResidualProgram,
        endpoint: crate::temporal_zoned_date_time::ZonedDateTimeRecord,
    ) -> Result<u128, JsError> {
        let mut day_fields = [Value::number(0.0); TEMPORAL_DURATION_FIELDS];
        day_fields[DURATION_DAYS_FIELD] = Value::number(1.0);
        let next_day_duration = self.temporal_duration_construct(p, &day_fields)?;
        let start = self.allocate_zoned_record(&endpoint);
        let next_day = self.temporal_zoned_date_time_arithmetic(
            p,
            Native::TemporalZonedDateTimeAdd,
            start,
            &[next_day_duration],
        )?;
        let Some(Cell::TemporalZonedDateTime { instant, .. }) = self.heap_reads().get(next_day)
        else {
            return Err(self.range_error(p, "Invalid relativeTo".into()));
        };
        Ok(instant
            .epoch_nanoseconds
            .abs_diff(endpoint.epoch_nanoseconds))
    }

    /// Rounds a zoned duration whose largest unit is days, carrying whole days out of the remainder.
    pub(super) fn round_zoned_day_balance(
        &mut self,
        p: &ResidualProgram,
        fields: &[f64; TEMPORAL_DURATION_FIELDS],
        smallest: usize,
        increment: i128,
        mode: RoundingMode,
        relative: &TemporalRelativeDate,
    ) -> Result<Value, JsError> {
        let (mut days, mut remainder, mut day_length) =
            self.zoned_relative_day_balance(p, relative, fields)?;
        let quantum =
            self.checked_quantum(p, duration_round_unit_nanoseconds(smallest), increment)?;
        remainder = self.round_to_quantum(p, remainder, quantum, mode)?;
        let direction = remainder.signum();
        while direction != 0 && remainder.unsigned_abs() >= day_length as u128 {
            days += direction;
            remainder -= direction * day_length;
            day_length = self
                .zoned_relative_day_balance(p, relative, &day_field_duration(days))?
                .2;
        }
        let mut result = [0.0; TEMPORAL_DURATION_FIELDS];
        result[DURATION_DAYS_FIELD] = days as f64;
        balance_duration_time_units(remainder, DURATION_HOURS_FIELD, &mut result);
        normalize_zero_fields(&mut result);
        self.validate_duration_fields(p, &result)?;
        self.make_temporal_duration(p, result)
    }

    pub(super) fn temporal_duration_round_zoned_time_as_days(
        &mut self,
        p: &ResidualProgram,
        fields: &[f64; TEMPORAL_DURATION_FIELDS],
        largest: usize,
        smallest: usize,
        increment: i128,
        mode: RoundingMode,
        relative_date: &TemporalRelativeDate,
    ) -> Result<Value, JsError> {
        let (mut days, mut remainder, day_length) =
            self.zoned_relative_day_balance(p, relative_date, fields)?;
        let quantum =
            self.checked_quantum(p, duration_round_unit_nanoseconds(smallest), increment)?;
        remainder = self.round_to_quantum(p, remainder, quantum, mode)?;
        let direction = remainder.signum();
        if direction != 0 && remainder.unsigned_abs() >= day_length as u128 {
            days += direction;
            remainder -= direction * day_length;
            if remainder != 0 {
                remainder = self.round_to_quantum(p, remainder, quantum, mode)?;
            }
        }
        let mut result = [0.0; TEMPORAL_DURATION_FIELDS];
        result[DURATION_DAYS_FIELD] = days as f64;
        balance_duration_time_units(remainder, largest, &mut result);
        normalize_zero_fields(&mut result);
        self.validate_duration_fields(p, &result)?;
        self.make_temporal_duration(p, result)
    }
}

/// The length of the smallest unit a zoned rounding balances in, before the increment.
fn rounding_unit_quantum(smallest: usize) -> i128 {
    if smallest < DURATION_HOURS_FIELD {
        DURATION_TIME_NANOSECOND_SCALES[DURATION_TIME_NANOSECOND_SCALES.len() - 1]
    } else {
        duration_round_unit_nanoseconds(smallest)
    }
}
