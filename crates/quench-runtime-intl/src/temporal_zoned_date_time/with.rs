use super::*;

/// The date, clock, and calendar of a ZonedDateTime.with result before its offset applies.
type ZonedWithLocal = (
    crate::temporal_date::IsoDate,
    [i32; ZONED_TIME_FIELD_COUNT],
    String,
);

#[quench_macros::ext(TemporalZonedDateTimeWithVm)]
impl Vm {
    fn temporal_zoned_date_time_with_calendar(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let Some(Cell::TemporalZonedDateTime { instant, .. }) = self.heap_reads().get(this) else {
            return Err(self.type_error(
                p,
                "Temporal.ZonedDateTime method called on incompatible receiver".into(),
            ));
        };
        let record_epoch = instant.epoch_nanoseconds;
        let record_time_zone = instant.time_zone.clone();
        let calendar_like = args.first().copied().unwrap_or(Value::UNDEFINED);
        let calendar = match self.heap_reads().get(calendar_like) {
            _ if self.heap_reads().is_string(calendar_like) => {
                let text = self.to_string(p, calendar_like)?;
                crate::temporal_date_parse::calendar_identifier_from_string(&text)
                    .ok_or_else(|| self.range_error(p, "Invalid calendar".into()))?
            }
            Some(Cell::TemporalPlainDate { calendar, .. })
            | Some(Cell::TemporalPlainDateTime { calendar, .. })
            | Some(Cell::TemporalPlainMonthDay { calendar, .. })
            | Some(Cell::TemporalPlainYearMonth { calendar, .. }) => calendar.to_string(),
            Some(Cell::TemporalZonedDateTime { .. }) => "iso8601".to_owned(),
            _ => return Err(self.type_error(p, "Invalid calendar".into())),
        };
        let constructor = self.temporal_zoned_date_time_intrinsic_constructor(p)?;
        self.make_temporal_zoned_date_time(
            p,
            constructor,
            ZonedDateTimeRecord {
                epoch_nanoseconds: record_epoch,
                time_zone: record_time_zone,
                calendar,
            },
        )
    }

    fn temporal_zoned_date_time_with_plain_time(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let receiver = self.zoned_receiver(p, this)?;
        let argument = args.first().copied().unwrap_or(Value::UNDEFINED);
        let epoch = if argument.is_undefined() {
            round_zoned_date_time_day(receiver.epoch_nanoseconds, &receiver.time_zone, "trunc")
                .ok_or_else(|| self.range_error(p, "Invalid epochNanoseconds".into()))?
        } else {
            self.zoned_epoch_with_plain_time(p, &receiver, argument)?
        };
        if epoch.unsigned_abs() > MAX_EPOCH_NANOSECONDS as u128 {
            return Err(self.range_error(p, "Invalid epochNanoseconds".into()));
        }
        let constructor = self.temporal_zoned_date_time_intrinsic_constructor(p)?;
        self.make_temporal_zoned_date_time(
            p,
            constructor,
            ZonedDateTimeRecord {
                epoch_nanoseconds: epoch,
                time_zone: receiver.time_zone,
                calendar: receiver.calendar,
            },
        )
    }

    /// The epoch nanoseconds of a ZonedDateTime whose time is replaced by a PlainTime or a time
    /// string, keeping its date and time zone.
    fn zoned_epoch_with_plain_time(
        &mut self,
        p: &ResidualProgram,
        receiver: &ZonedDateTimeRecord,
        argument: Value,
    ) -> Result<i128, JsError> {
        if self.heap_reads().is_symbol(argument) {
            return Err(self.type_error(p, "Invalid time".into()));
        }
        if !self.is_string(argument) && !self.is_object_like(argument) {
            return Err(self.type_error(p, "Invalid time".into()));
        }
        let fields = zoned_date_time_fields(receiver.epoch_nanoseconds, &receiver.time_zone)
            .ok_or_else(|| self.range_error(p, "Invalid epochNanoseconds".into()))?;
        let time = if self.is_string(argument) {
            crate::temporal_plain_date_time_conversion::parse_time_string(self, p, argument)
                .map_err(|_| self.range_error(p, "Invalid time".into()))?
        } else {
            crate::temporal_plain_date_time_conversion::to_time(self, p, argument)?
        };
        let resolved = self.make_zoned_date_time_from_local(
            p,
            crate::temporal_date::IsoDate {
                year: fields[ZONED_FIELD_YEAR],
                month: fields[ZONED_FIELD_MONTH] as u32,
                day: fields[ZONED_FIELD_DAY] as u32,
            },
            time.map(|field| field as u32),
            receiver.calendar.clone(),
            receiver.time_zone.clone(),
            "compatible",
        )?;
        let Some(Cell::TemporalZonedDateTime { instant, .. }) = self.heap_reads().get(resolved)
        else {
            return Err(self.type_error(p, "Invalid ZonedDateTime".into()));
        };
        Ok(instant.epoch_nanoseconds)
    }

    fn temporal_zoned_date_time_with(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let receiver = self.zoned_receiver(p, this)?;
        let partial = args.first().copied().unwrap_or(Value::UNDEFINED);
        let supplied = self.zoned_with_partial_fields(p, partial, &receiver.calendar)?;
        let options =
            self.zoned_with_options(p, args.get(1).copied().unwrap_or(Value::UNDEFINED))?;
        self.check_zoned_with_fields(p, &supplied)?;
        let (epoch_nanoseconds, calendar) =
            self.zoned_with_resolved(p, &receiver, &supplied, &options)?;
        let constructor = self.temporal_zoned_date_time_intrinsic_constructor(p)?;
        self.make_temporal_zoned_date_time(
            p,
            constructor,
            ZonedDateTimeRecord {
                epoch_nanoseconds,
                time_zone: receiver.time_zone,
                calendar,
            },
        )
    }

    /// Rejects a ZonedDateTime.with object that supplies no field, or an invalid offset.
    fn check_zoned_with_fields(
        &mut self,
        p: &ResidualProgram,
        supplied: &[(&str, ZonedFieldValue)],
    ) -> Result<(), JsError> {
        if supplied
            .iter()
            .all(|(_, value)| matches!(value, ZonedFieldValue::Undefined))
        {
            return Err(self.type_error(p, "Insufficient date-time data".into()));
        }
        if let Some((_, ZonedFieldValue::String(offset))) =
            supplied.iter().find(|(name, _)| *name == "offset")
            && parse_offset_nanoseconds(offset).is_none()
        {
            return Err(self.range_error(p, "Invalid offset".into()));
        }
        Ok(())
    }

    /// The epoch nanoseconds and calendar of a ZonedDateTime.with result: the supplied date and
    /// time fields replace the receiver's, and the offset resolves the local date-time.
    fn zoned_with_resolved(
        &mut self,
        p: &ResidualProgram,
        receiver: &ZonedDateTimeRecord,
        supplied: &[(&str, ZonedFieldValue)],
        options: &ZonedWithOptions,
    ) -> Result<(i128, String), JsError> {
        let (date, time, calendar) =
            self.zoned_with_local_fields(p, receiver, supplied, options)?;
        if options.primitive {
            return Err(self.type_error(p, "Invalid options".into()));
        }
        let epoch_nanoseconds = self.zoned_with_epoch(
            p,
            supplied,
            date,
            time.map(|field| field as u32),
            receiver,
            options,
        )?;
        Ok((epoch_nanoseconds, calendar))
    }

    /// The date, clock, and calendar that a ZonedDateTime.with object resolves to before its
    /// offset is applied.
    fn zoned_with_local_fields(
        &mut self,
        p: &ResidualProgram,
        receiver: &ZonedDateTimeRecord,
        supplied: &[(&str, ZonedFieldValue)],
        options: &ZonedWithOptions,
    ) -> Result<ZonedWithLocal, JsError> {
        let fields = zoned_date_time_fields(receiver.epoch_nanoseconds, &receiver.time_zone)
            .ok_or_else(|| self.range_error(p, "Invalid epochNanoseconds".into()))?;
        let [year, month, day, ..] = fields;
        let date = self.zoned_with_date(
            p,
            supplied,
            (year, month, day),
            &receiver.calendar,
            &options.overflow,
        )?;
        let (year, month, day, calendar) = self.temporal_plain_date_slots(p, date)?;
        let time = self.zoned_with_time(p, supplied, clock_fields(fields), &options.overflow)?;
        Ok((
            crate::temporal_date::IsoDate { year, month, day },
            time,
            calendar,
        ))
    }
}

/// The hour, minute, second, and sub-second fields of a zoned field array.
fn clock_fields(fields: [i32; 9]) -> [i32; ZONED_TIME_FIELD_COUNT] {
    let [
        _,
        _,
        _,
        hour,
        minute,
        second,
        millisecond,
        microsecond,
        nanosecond,
    ] = fields;
    [hour, minute, second, millisecond, microsecond, nanosecond]
}
