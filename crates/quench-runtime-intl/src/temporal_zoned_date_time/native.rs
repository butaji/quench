use super::*;

#[quench_macros::ext(TemporalZonedDateTimeNativeVm)]
impl Vm {
    pub(super) fn temporal_zoned_date_time_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::TemporalZonedDateTimeAdd | Native::TemporalZonedDateTimeSubtract => {
                self.temporal_zoned_date_time_arithmetic(p, native, this, args)
            }
            Native::TemporalZonedDateTimeGetTimeZoneTransition => {
                self.temporal_zoned_date_time_transition(p, this, args)
            }
            Native::TemporalZonedDateTimeStartOfDay => {
                self.temporal_zoned_date_time_start_of_day(p, this)
            }
            Native::TemporalZonedDateTimeRound => {
                self.temporal_zoned_date_time_round(p, this, args)
            }
            Native::TemporalZonedDateTimeUntil | Native::TemporalZonedDateTimeSince => {
                self.temporal_zoned_date_time_difference(p, native, this, args)
            }
            Native::TemporalZonedDateTimeWith => self.temporal_zoned_date_time_with(p, this, args),
            Native::TemporalZonedDateTimeWithCalendar => {
                self.temporal_zoned_date_time_with_calendar(p, this, args)
            }
            Native::TemporalZonedDateTimeWithPlainTime => {
                self.temporal_zoned_date_time_with_plain_time(p, this, args)
            }
            _ => self.temporal_zoned_date_time_value_native(p, native, this, args),
        }
    }

    fn temporal_zoned_date_time_value_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::TemporalZonedDateTimeFrom => self.zoned_date_time_from(p, args),
            Native::TemporalZonedDateTimeCompare => self.zoned_date_time_compare(p, args),
            Native::TemporalZonedDateTimeEquals => self.zoned_date_time_equals(p, this, args),
            Native::TemporalZonedDateTimeWithTimeZone => {
                self.zoned_date_time_with_time_zone(p, this, args)
            }
            Native::TemporalZonedDateTimeToLocaleString => {
                self.temporal_to_locale_string(p, this, args)
            }
            Native::TemporalZonedDateTimeToString | Native::TemporalZonedDateTimeToJSON => {
                self.zoned_date_time_to_string_native(p, native, this, args)
            }
            Native::TemporalZonedDateTime => {
                Err(self.type_error(p, "Temporal.ZonedDateTime requires new".into()))
            }
            Native::TemporalZonedDateTimeToInstant
            | Native::TemporalZonedDateTimeToPlainDate
            | Native::TemporalZonedDateTimeToPlainDateTime
            | Native::TemporalZonedDateTimeToPlainTime
            | Native::TemporalZonedDateTimeValueOf => {
                self.zoned_date_time_conversion(p, native, this)
            }
            _ => self.temporal_zoned_date_time_getter_native(p, native, this),
        }
    }

    fn zoned_date_time_from(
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
        let constructor = self.temporal_zoned_date_time_intrinsic_constructor(p)?;
        self.make_temporal_zoned_date_time(p, constructor, input)
    }

    fn zoned_date_time_compare(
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

    fn zoned_date_time_equals(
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

    fn zoned_date_time_with_time_zone(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let receiver = self.zoned_receiver(p, this)?;
        let zone = args.first().copied().unwrap_or(Value::UNDEFINED);
        let time_zone = self.temporal_timezone_id(p, zone)?;
        let constructor = self.temporal_zoned_date_time_intrinsic_constructor(p)?;
        self.make_temporal_zoned_date_time(
            p,
            constructor,
            ZonedDateTimeRecord {
                time_zone,
                ..receiver
            },
        )
    }

    fn zoned_date_time_to_string_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let options = if native == Native::TemporalZonedDateTimeToJSON {
            ZonedDateTimeStringOptions::default()
        } else {
            self.temporal_zoned_date_time_string_options(
                p,
                args.first().copied().unwrap_or(Value::UNDEFINED),
            )?
        };
        self.temporal_zoned_date_time_to_string(p, this, options)
    }
}
