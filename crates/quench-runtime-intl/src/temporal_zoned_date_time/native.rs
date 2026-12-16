use super::*;

#[quench_macros::ext(TemporalZonedDateTimeNativeVm)]
impl Vm {
    pub(super) fn zoned_date_time_from(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let options = args.get(1).copied().unwrap_or(Value::UNDEFINED);
        let input = self.temporal_zoned_date_time_record(
            p,
            args.first().copied().unwrap_or(Value::UNDEFINED),
            options,
        )?;
        self.make_intrinsic_zoned_date_time(p, input)
    }

    pub(super) fn zoned_date_time_compare(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let left = self.temporal_zoned_date_time_compare_record(
            p,
            args.first().copied().unwrap_or(Value::UNDEFINED),
        )?;
        let right = self.temporal_zoned_date_time_compare_record(
            p,
            args.get(1).copied().unwrap_or(Value::UNDEFINED),
        )?;
        let ordering = left.epoch_nanoseconds.cmp(&right.epoch_nanoseconds);
        Ok(Value::number(f64::from(ordering as i8)))
    }

    pub(super) fn zoned_date_time_equals(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let receiver = self.zoned_receiver(p, this)?;
        let other = self.temporal_zoned_date_time_record(
            p,
            args.first().copied().unwrap_or(Value::UNDEFINED),
            Value::UNDEFINED,
        )?;
        let equal = receiver.epoch_nanoseconds == other.epoch_nanoseconds
            && zoned_time_zones_equivalent(&receiver.time_zone, &other.time_zone)
            && receiver.calendar == other.calendar;
        Ok(if equal { Value::TRUE } else { Value::FALSE })
    }

    pub(super) fn zoned_date_time_with_time_zone(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let receiver = self.zoned_receiver(p, this)?;
        let zone = args.first().copied().unwrap_or(Value::UNDEFINED);
        let time_zone = self.temporal_timezone_id(p, zone)?;
        self.make_intrinsic_zoned_date_time(p, ZonedDateTimeRecord {
            time_zone,
            ..receiver
        })
    }

    pub(super) fn temporal_zoned_date_time_to_string_method(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let options = self.temporal_zoned_date_time_string_options(
            p,
            args.first().copied().unwrap_or(Value::UNDEFINED),
        )?;
        self.temporal_zoned_date_time_to_string(p, this, options)
    }

    pub(super) fn temporal_zoned_date_time_to_json(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.temporal_zoned_date_time_to_string(p, this, ZonedDateTimeStringOptions::default())
    }

    pub(super) fn temporal_zoned_date_time_value_of(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.zoned_receiver(p, this)?;
        Err(self.type_error(p, "Cannot convert ZonedDateTime to a number".into()))
    }

    pub(super) fn temporal_zoned_date_time_to_instant(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        let receiver = self.zoned_receiver(p, this)?;
        let constructor = self.temporal_intrinsic(p, "Instant")?;
        self.make_temporal_instant(p, receiver.epoch_nanoseconds, constructor)
    }

    pub(super) fn temporal_zoned_date_time_to_plain_date(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        let (fields, calendar) = self.zoned_conversion_fields(p, this)?;
        self.zoned_to_plain_date(p, fields, calendar)
    }

    pub(super) fn temporal_zoned_date_time_to_plain_time(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        let (fields, _) = self.zoned_conversion_fields(p, this)?;
        self.zoned_to_plain_time(p, fields)
    }

    pub(super) fn temporal_zoned_date_time_to_plain_date_time(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        let (fields, calendar) = self.zoned_conversion_fields(p, this)?;
        self.zoned_to_plain_date_time(p, fields, calendar)
    }

    /// The local fields and calendar of a ZonedDateTime receiver, for its conversions.
    fn zoned_conversion_fields(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<([i32; 9], CalendarId), JsError> {
        let receiver = self.zoned_receiver(p, this)?;
        let fields = self.zoned_local_fields(p, receiver.epoch_nanoseconds, &receiver.time_zone)?;
        Ok((fields, receiver.calendar))
    }

    /// The PlainDate of a ZonedDateTime's local date, in its calendar.
    fn zoned_to_plain_date(
        &mut self,
        p: &ResidualProgram,
        fields: [i32; 9],
        calendar: CalendarId,
    ) -> Result<Value, JsError> {
        let [year, month, day, ..] = fields;
        let constructor = self.temporal_intrinsic(p, "PlainDate")?;
        let date = crate::temporal_date::checked_iso_date(year, month, day)
            .ok_or_else(|| self.range_error(p, "Invalid PlainDate".into()))?;
        self.make_temporal_plain_date(p, date, calendar, constructor)
    }

    /// The PlainTime of a ZonedDateTime's local clock.
    fn zoned_to_plain_time(&mut self, p: &ResidualProgram, fields: [i32; 9]) -> Result<Value, JsError> {
        let [_, _, _, hour, minute, second, millisecond, microsecond, nanosecond] = fields;
        self.temporal_plain_time_object(p, [
            hour,
            minute,
            second,
            millisecond,
            microsecond,
            nanosecond,
        ])
    }

    /// The PlainDateTime of a ZonedDateTime's local date and time, in its calendar.
    fn zoned_to_plain_date_time(
        &mut self,
        p: &ResidualProgram,
        fields: [i32; 9],
        calendar: CalendarId,
    ) -> Result<Value, JsError> {
        let [
            year,
            month,
            day,
            hour,
            minute,
            second,
            millisecond,
            microsecond,
            nanosecond,
        ] = fields;
        let constructor = self.temporal_intrinsic(p, "PlainDateTime")?;
        let args = [
            Value::number(f64::from(year)),
            Value::number(f64::from(month)),
            Value::number(f64::from(day)),
            Value::number(f64::from(hour)),
            Value::number(f64::from(minute)),
            Value::number(f64::from(second)),
            Value::number(f64::from(millisecond)),
            Value::number(f64::from(microsecond)),
            Value::number(f64::from(nanosecond)),
            self.allocate_string(calendar.name().into()),
        ];
        self.temporal_plain_date_time_construct(p, &args, constructor)
    }

    pub(super) fn zoned_hours_in_day(
        &mut self,
        p: &ResidualProgram,
        epoch: i128,
        zone: &str,
    ) -> Result<Value, JsError> {
        let (start, next_start) = zoned_date_time_day_bounds(epoch, zone).ok_or_else(|| {
            self.range_error(p, "ZonedDateTime day boundary is out of range".into())
        })?;
        if next_start.unsigned_abs() > MAX_EPOCH_NANOSECONDS as u128 {
            return Err(self.range_error(p, "ZonedDateTime day boundary is out of range".into()));
        }
        Ok(Value::number(
            (next_start - start) as f64 / NANOSECONDS_PER_HOUR as f64,
        ))
    }
}
