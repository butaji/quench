use super::*;

#[quench_macros::ext(TemporalZonedDateTimeGettersVm)]
impl Vm {
    fn zoned_date_time_conversion(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
    ) -> Result<Value, JsError> {
        let receiver = self.zoned_receiver(p, this)?;
        if native == Native::TemporalZonedDateTimeValueOf {
            return Err(self.type_error(p, "Cannot convert ZonedDateTime to a number".into()));
        }
        if native == Native::TemporalZonedDateTimeToInstant {
            let constructor = self.temporal_instant_constructor(p)?;
            return self.make_temporal_instant(p, receiver.epoch_nanoseconds, constructor);
        }
        let ZonedDateTimeRecord {
            epoch_nanoseconds,
            time_zone,
            calendar,
        } = receiver;
        let fields = zoned_date_time_fields(epoch_nanoseconds, &time_zone)
            .ok_or_else(|| self.range_error(p, "Invalid epochNanoseconds".into()))?;
        match native {
            Native::TemporalZonedDateTimeToPlainDate => {
                self.zoned_to_plain_date(p, fields, calendar)
            }
            Native::TemporalZonedDateTimeToPlainTime => self.zoned_to_plain_time(fields),
            _ => self.zoned_to_plain_date_time(p, fields, calendar),
        }
    }

    /// The PlainDate of a ZonedDateTime's local date, in its calendar.
    fn zoned_to_plain_date(
        &mut self,
        p: &ResidualProgram,
        fields: [i32; 9],
        calendar: String,
    ) -> Result<Value, JsError> {
        let [year, month, day, ..] = fields;
        let constructor = self.temporal_plain_date_constructor(p)?;
        let date = crate::temporal_date::checked_iso_date(year, month, day)
            .ok_or_else(|| self.range_error(p, "Invalid PlainDate".into()))?;
        self.make_temporal_plain_date(p, date, calendar, constructor)
    }

    /// The PlainTime of a ZonedDateTime's local clock.
    fn zoned_to_plain_time(&mut self, fields: [i32; 9]) -> Result<Value, JsError> {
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
        self.temporal_plain_time_object([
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
        calendar: String,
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
        let constructor = self.temporal_plain_date_time_constructor(p)?;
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
            self.allocate_string(calendar.into()),
        ];
        self.temporal_plain_date_time_construct(p, &args, constructor)
    }

    fn temporal_zoned_date_time_getter_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
    ) -> Result<Value, JsError> {
        let ZonedDateTimeRecord {
            epoch_nanoseconds: epoch,
            time_zone: zone,
            calendar,
        } = self.zoned_receiver(p, this)?;
        match native {
            Native::TemporalZonedDateTimeEpochNanosecondsGetter => {
                Ok(self.allocate_cell(Cell::bigint(epoch.into())))
            }
            Native::TemporalZonedDateTimeEpochMillisecondsGetter => Ok(Value::number(
                epoch.div_euclid(i128::from(NANOSECONDS_PER_MILLISECOND)) as f64,
            )),
            Native::TemporalZonedDateTimeHoursInDayGetter => {
                self.zoned_hours_in_day(p, epoch, &zone)
            }
            Native::TemporalZonedDateTimeOffsetGetter => {
                let offset = timezone_offset_nanoseconds(&zone, epoch)
                    .ok_or_else(|| self.range_error(p, "Invalid time-zone offset".into()))?;
                Ok(self.allocate_string(format_offset_nanoseconds(offset).into()))
            }
            Native::TemporalZonedDateTimeOffsetNanosecondsGetter => {
                let offset = timezone_offset_nanoseconds(&zone, epoch)
                    .ok_or_else(|| self.range_error(p, "Invalid time-zone offset".into()))?;
                Ok(Value::number(offset as f64))
            }
            Native::TemporalZonedDateTimeTimeZoneIdGetter => Ok(self.allocate_string(zone.into())),
            Native::TemporalZonedDateTimeCalendarIdGetter => {
                Ok(self.allocate_string(calendar.into()))
            }
            _ => self.zoned_calendar_getter(p, native, epoch, &zone, &calendar),
        }
    }

    fn zoned_hours_in_day(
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

    fn zoned_calendar_getter(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        epoch: i128,
        zone: &str,
        calendar: &str,
    ) -> Result<Value, JsError> {
        let fields = zoned_date_time_fields(epoch, zone)
            .ok_or_else(|| self.range_error(p, "Invalid epochNanoseconds".into()))?;
        let [year, month, day, ..] = fields;
        let iso = zoned_iso_date(year, month, day);
        let calendar_fields =
            quench_intl::calendar_fields_from_iso(year, month as u32, day as u32, calendar);
        if native == Native::TemporalZonedDateTimeMonthCodeGetter {
            let month_code = calendar_month_code(month, calendar_fields);
            return Ok(self.allocate_string(month_code.into()));
        }
        if let Some(value) = clock_getter_value(native, fields) {
            return Ok(Value::number(f64::from(value)));
        }
        match calendar_date_part(native, (year, month, day), &calendar_fields) {
            Some(value) => Ok(Value::number(f64::from(value))),
            None => {
                self.zoned_length_getter(p, native, (year, month, iso), calendar, calendar_fields)
            }
        }
    }

    fn zoned_length_getter(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        (year, month, iso): (i32, i32, crate::temporal_date::IsoDate),
        calendar: &str,
        calendar_fields: Option<quench_intl::CalendarDate>,
    ) -> Result<Value, JsError> {
        let value = match native {
            Native::TemporalZonedDateTimeDaysInWeekGetter => {
                crate::temporal_date::ISO_DAYS_PER_WEEK as i32
            }
            Native::TemporalZonedDateTimeDaysInMonthGetter => calendar_fields.as_ref().map_or_else(
                || crate::temporal_date::iso_days_in_month(year, month).unwrap_or_default(),
                |fields| fields.days_in_month as i32,
            ),
            Native::TemporalZonedDateTimeDaysInYearGetter => calendar_fields.as_ref().map_or_else(
                || crate::temporal_date::iso_days_in_year(year) as i32,
                |fields| fields.days_in_year as i32,
            ),
            Native::TemporalZonedDateTimeMonthsInYearGetter => calendar_fields
                .as_ref()
                .map_or(crate::temporal_date::ISO_MONTHS_PER_YEAR, |fields| {
                    fields.months_in_year as i32
                }),
            Native::TemporalZonedDateTimeDayOfYearGetter => {
                i32::try_from(calendar_fields.as_ref().map_or_else(
                    || crate::temporal_date::iso_day_of_year(iso),
                    |fields| fields.day_of_year,
                ))
                .unwrap_or_default()
            }
            Native::TemporalZonedDateTimeDayOfWeekGetter => {
                i32::try_from(crate::temporal_date::iso_day_of_week(iso)).unwrap_or_default()
            }
            _ => return self.zoned_era_or_week_getter(p, native, iso, calendar, calendar_fields),
        };
        Ok(Value::number(f64::from(value)))
    }

    fn zoned_era_or_week_getter(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        iso: crate::temporal_date::IsoDate,
        calendar: &str,
        calendar_fields: Option<quench_intl::CalendarDate>,
    ) -> Result<Value, JsError> {
        match native {
            Native::TemporalZonedDateTimeEraGetter => Ok(calendar_fields
                .and_then(|fields| fields.era)
                .map_or(Value::UNDEFINED, |era| self.allocate_string(era.into()))),
            Native::TemporalZonedDateTimeEraYearGetter => Ok(calendar_fields
                .and_then(|fields| fields.era_year)
                .map_or(Value::UNDEFINED, |year| Value::number(f64::from(year)))),
            Native::TemporalZonedDateTimeInLeapYearGetter => Ok(
                if calendar_fields.map_or_else(
                    || crate::temporal_date::iso_is_leap_year(iso.year),
                    |fields| fields.is_leap_year,
                ) {
                    Value::TRUE
                } else {
                    Value::FALSE
                },
            ),
            Native::TemporalZonedDateTimeWeekOfYearGetter => {
                Ok(crate::temporal_date::temporal_iso_week(iso, calendar)
                    .map_or(Value::UNDEFINED, |(week, _)| Value::number(f64::from(week))))
            }
            Native::TemporalZonedDateTimeYearOfWeekGetter => {
                Ok(crate::temporal_date::temporal_iso_week(iso, calendar)
                    .map_or(Value::UNDEFINED, |(_, year)| Value::number(f64::from(year))))
            }
            _ => Err(self.type_error(p, "Unsupported ZonedDateTime getter".into())),
        }
    }
}

/// The year, month, or day of a ZonedDateTime in its calendar, or `None` for another getter.
fn calendar_date_part(
    native: Native,
    (year, month, day): (i32, i32, i32),
    calendar_fields: &Option<quench_intl::CalendarDate>,
) -> Option<i32> {
    Some(match native {
        Native::TemporalZonedDateTimeYearGetter => {
            calendar_fields.as_ref().map_or(year, |fields| fields.year)
        }
        Native::TemporalZonedDateTimeMonthGetter => calendar_fields
            .as_ref()
            .map_or(month, |fields| fields.month as i32),
        Native::TemporalZonedDateTimeDayGetter => calendar_fields
            .as_ref()
            .map_or(day, |fields| fields.day as i32),
        _ => return None,
    })
}

/// The month code of a ZonedDateTime in its calendar, or its ISO month when the calendar has no
/// fields for the date.
fn calendar_month_code(month: i32, calendar_fields: Option<quench_intl::CalendarDate>) -> String {
    calendar_fields.map_or_else(
        || format!("M{:0width$}", month, width = ISO_MONTH_DIGITS),
        |fields| fields.month_code,
    )
}

/// The clock value of a clock getter of a ZonedDateTime, or `None` for another getter.
fn clock_getter_value(native: Native, fields: [i32; 9]) -> Option<i32> {
    let index = ZONED_CLOCK_GETTERS
        .iter()
        .position(|getter| *getter == native)?;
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
        .get(index)
        .copied()
}
