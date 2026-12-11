use super::*;

#[quench_macros::ext(TemporalDurationTotalVm)]
impl Vm {
    pub(super) fn temporal_duration_total(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let fields = self.duration_fields(p, this)?;
        let options = args.first().copied().unwrap_or(Value::UNDEFINED);
        let (unit, relative_date) = self.total_unit_and_relative(p, options)?;
        let index = self.total_unit_index(p, &unit)?;
        self.validate_total_relative(p, &fields, index, relative_date.as_ref())?;
        if let Some(total) = self.zoned_duration_total(p, &fields, index, relative_date.as_ref())? {
            return Ok(Value::number(total));
        }
        let has_date_units = index < DURATION_DAYS_FIELD
            || fields[..=DURATION_DAYS_FIELD]
                .iter()
                .any(|value| *value != 0.0);
        if has_date_units && let Some(relative_date) = relative_date {
            return self.temporal_duration_total_relative_date(
                p,
                &fields,
                index,
                relative_date.iso_date,
            );
        }
        let divisor = DURATION_TIME_NANOSECOND_SCALES[index - DURATION_DAYS_FIELD];
        Ok(Value::number(divide_duration_nanos(
            self.duration_time_nanos(&fields),
            divisor,
        )))
    }

    fn total_unit_index(&mut self, p: &ResidualProgram, unit: &str) -> Result<usize, JsError> {
        let unit = unit.strip_suffix('s').unwrap_or(unit);
        DURATION_FIELDS
            .iter()
            .position(|field| field.strip_suffix('s').unwrap_or(field) == unit)
            .ok_or_else(|| self.range_error(p, "Invalid unit".into()))
    }

    fn validate_total_relative(
        &mut self,
        p: &ResidualProgram,
        fields: &[f64; TEMPORAL_DURATION_FIELDS],
        index: usize,
        relative: Option<&TemporalRelativeDate>,
    ) -> Result<(), JsError> {
        if index == DURATION_DAYS_FIELD
            && let Some(zoned) = relative.and_then(|relative| relative.zoned.as_ref())
        {
            self.validate_zoned_relative_next_day(p, zoned)?;
        }
        if relative.is_some_and(|relative| self.relative_duration_is_out_of_range(relative, fields))
        {
            return Err(self.range_error(p, "Invalid relativeTo range".into()));
        }
        let has_calendar_units = index < DURATION_DAYS_FIELD
            || fields[..DURATION_DAYS_FIELD]
                .iter()
                .any(|value| *value != 0.0);
        if has_calendar_units && relative.is_none() {
            return Err(self.range_error(p, "relativeTo required".into()));
        }
        Ok(())
    }

    /// The unit named by a `total` call, with its `relativeTo` date when one is given.
    fn total_unit_and_relative(
        &mut self,
        p: &ResidualProgram,
        options: Value,
    ) -> Result<(String, Option<TemporalRelativeDate>), JsError> {
        match self.heap_reads().get(options) {
            _ if let Some(text) = self.heap_reads().string(options) => Ok((text.to_string(), None)),
            _ if self.is_object_like(options) => {
                let relative_to_atom = self.intern_atom("relativeTo");
                let relative_to = self.get_property(p, options, relative_to_atom)?;
                let relative_date = if relative_to.is_undefined() {
                    None
                } else {
                    Some(self.temporal_relative_date(p, relative_to)?)
                };
                let unit_atom = self.intern_atom("unit");
                let unit = self.get_property(p, options, unit_atom)?;
                if unit.is_undefined() {
                    return Err(self.range_error(p, "unit is required".into()));
                }
                Ok((self.to_string(p, unit)?, relative_date))
            }
            _ => Err(self.type_error(p, "Options must be an object or unit string".into())),
        }
    }

    /// The total of a duration in a unit when a zoned `relativeTo` makes the unit calendar-aware.
    fn zoned_duration_total(
        &mut self,
        p: &ResidualProgram,
        fields: &[f64; TEMPORAL_DURATION_FIELDS],
        index: usize,
        relative: Option<&TemporalRelativeDate>,
    ) -> Result<Option<f64>, JsError> {
        let Some(relative) = relative.filter(|relative| relative.zoned.is_some()) else {
            return Ok(None);
        };
        if index == DURATION_DAYS_FIELD {
            let (days, remainder, day_length) =
                self.zoned_relative_day_balance(p, relative, fields)?;
            return Ok(Some(days as f64 + remainder as f64 / day_length as f64));
        }
        if !fields[..=DURATION_DAYS_FIELD]
            .iter()
            .any(|value| *value != 0.0)
        {
            return Ok(None);
        }
        if index == DURATION_MONTHS_FIELD {
            return Ok(Some(self.zoned_relative_month_total(p, relative, fields)?));
        }
        if index >= DURATION_HOURS_FIELD {
            let nanoseconds = self.relative_duration_nanoseconds(p, relative, fields)?;
            let divisor = DURATION_TIME_NANOSECOND_SCALES[index - DURATION_DAYS_FIELD];
            return Ok(Some(divide_duration_nanos(nanoseconds, divisor)));
        }
        Ok(None)
    }

    pub(super) fn temporal_duration_total_relative_date(
        &mut self,
        p: &ResidualProgram,
        fields: &[f64; TEMPORAL_DURATION_FIELDS],
        unit: usize,
        start: quench_temporal::IsoDate,
    ) -> Result<Value, JsError> {
        let fields = std::array::from_fn(|index| fields[index] as i128);
        let total = quench_temporal::total_duration(start, fields, unit)
            .ok_or_else(|| self.range_error(p, "Invalid relativeTo".into()))?;
        Ok(Value::number(total))
    }
}
