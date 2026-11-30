use super::*;

#[quench_macros::ext(TemporalZonedDateTimeArithmeticVm)]
impl Vm {
    pub(super) fn temporal_zoned_date_time_arithmetic(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let ZonedDateTimeRecord {
            epoch_nanoseconds,
            time_zone,
            calendar,
        } = self.zoned_receiver(p, this)?;
        let mut duration =
            self.duration_record(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
        let options = args.get(1).copied().unwrap_or(Value::UNDEFINED);
        let constrain = self.plain_date_overflow(p, options)?;
        self.validate_duration_fields(p, &duration)?;
        if native == Native::TemporalZonedDateTimeSubtract {
            duration.iter_mut().for_each(|field| *field = -*field);
        }
        let fields = zoned_date_time_fields(epoch_nanoseconds, &time_zone)
            .ok_or_else(|| self.range_error(p, "Invalid epochNanoseconds".into()))?;
        let date_time_constructor = self.temporal_plain_date_time_constructor(p)?;
        let date_time_args = [
            Value::number(f64::from(fields[ZONED_FIELD_YEAR])),
            Value::number(f64::from(fields[ZONED_FIELD_MONTH])),
            Value::number(f64::from(fields[ZONED_FIELD_DAY])),
            Value::number(f64::from(fields[ZONED_FIELD_HOUR])),
            Value::number(f64::from(fields[ZONED_FIELD_MINUTE])),
            Value::number(f64::from(fields[ZONED_FIELD_SECOND])),
            Value::number(f64::from(fields[ZONED_FIELD_MILLISECOND])),
            Value::number(f64::from(fields[ZONED_FIELD_MICROSECOND])),
            Value::number(f64::from(fields[ZONED_FIELD_NANOSECOND])),
            self.allocate_string(calendar.clone().into()),
        ];
        let local_date_time =
            self.temporal_plain_date_time_construct(p, &date_time_args, date_time_constructor)?;
        let mut date_duration = duration;
        date_duration[crate::temporal_date_arithmetic::DURATION_HOURS_FIELD..].fill(0.0);
        let has_date_duration = date_duration
            [..=crate::temporal_date_arithmetic::DURATION_DAYS_FIELD]
            .iter()
            .any(|field| *field != 0.0);
        let date_duration_args = date_duration.map(Value::number);
        let date_duration = self.temporal_duration_construct(p, &date_duration_args)?;
        let internal_options = self.object();
        let overflow_key = self.intern_atom("overflow");
        let overflow = if constrain { "constrain" } else { "reject" };
        let overflow = self.allocate_string(overflow.into());
        self.set_property(internal_options, overflow_key, overflow)?;
        let local_date_time = self.temporal_plain_date_time_arithmetic(
            p,
            Native::TemporalPlainDateTimeAdd,
            local_date_time,
            &[date_duration, internal_options],
        )?;
        let (date, time, _) = self.temporal_plain_date_time_slots(p, local_date_time)?;
        let date_epoch = if has_date_duration {
            zoned_local_epoch_from_iso_fields(date, time, &time_zone, "compatible")
                .ok_or_else(|| self.range_error(p, "Invalid local date-time".into()))?
        } else {
            epoch_nanoseconds
        };
        let time_delta = duration[crate::temporal_date_arithmetic::DURATION_HOURS_FIELD..]
            .iter()
            .zip(crate::temporal_date_arithmetic::TIME_UNIT_NANOSECOND_SCALES)
            .map(|(value, scale)| *value as i128 * scale)
            .sum::<i128>();
        let epoch_nanoseconds = date_epoch + time_delta;
        let constructor = self.temporal_zoned_date_time_intrinsic_constructor(p)?;
        self.make_temporal_zoned_date_time(
            p,
            constructor,
            ZonedDateTimeRecord {
                epoch_nanoseconds,
                time_zone,
                calendar,
            },
        )
    }

    fn temporal_zoned_date_time_transition(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let ZonedDateTimeRecord {
            epoch_nanoseconds,
            time_zone,
            calendar,
        } = self.zoned_receiver(p, this)?;
        let options = args
            .first()
            .copied()
            .ok_or_else(|| self.type_error(p, "Missing options".into()))?;
        if self.heap_reads().is_symbol(options) {
            return Err(self.type_error(p, "Invalid options".into()));
        }
        let direction = if let Some(value) = self.heap_reads().string(options) {
            value.to_string()
        } else {
            if !self.is_object_like(options) {
                return Err(self.type_error(p, "Invalid options".into()));
            }
            let direction_atom = self.intern_atom("direction");
            let direction = self.get_property(p, options, direction_atom)?;
            if self.heap_reads().is_symbol(direction) {
                return Err(self.type_error(p, "Invalid direction".into()));
            }
            self.to_string(p, direction)?
        };
        if direction != "next" && direction != "previous" {
            return Err(self.range_error(p, "Invalid direction".into()));
        }
        let Some(transition) = find_time_zone_transition(&time_zone, epoch_nanoseconds, &direction)
        else {
            return Ok(Value::NULL);
        };
        let constructor = self.temporal_zoned_date_time_intrinsic_constructor(p)?;
        self.make_temporal_zoned_date_time(
            p,
            constructor,
            ZonedDateTimeRecord {
                epoch_nanoseconds: transition,
                time_zone,
                calendar,
            },
        )
    }

    fn temporal_zoned_date_time_start_of_day(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        let ZonedDateTimeRecord {
            epoch_nanoseconds,
            time_zone,
            calendar,
        } = self.zoned_receiver(p, this)?;
        let at_epoch_limit = epoch_nanoseconds.unsigned_abs() >= MAX_EPOCH_NANOSECONDS as u128;
        if at_epoch_limit && !ZERO_OFFSET_TIME_ZONES.contains(&time_zone.as_str()) {
            return Err(self.range_error(p, "Invalid epochNanoseconds".into()));
        }
        if at_epoch_limit {
            return Ok(this);
        }
        let midnight = round_zoned_date_time_day(epoch_nanoseconds, &time_zone, "trunc")
            .ok_or_else(|| self.range_error(p, "Invalid epochNanoseconds".into()))?;
        let constructor = self.temporal_zoned_date_time_intrinsic_constructor(p)?;
        self.make_temporal_zoned_date_time(
            p,
            constructor,
            ZonedDateTimeRecord {
                epoch_nanoseconds: midnight,
                time_zone,
                calendar,
            },
        )
    }
}

