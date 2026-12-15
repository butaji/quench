use super::with::clock_fields;
use super::*;

/// A ZonedDateTime receiver's calendar, with its local fields read once.
struct ZonedReading {
    calendar: CalendarId,
    fields: [i32; 9],
    iso: crate::temporal_date::IsoDate,
    calendar_fields: Option<quench_intl::CalendarDate>,
}

/// The position of each clock field in `clock_fields`, from the second on (the hour and minute are 0 and 1).
const CLOCK_SECOND_INDEX: usize = 2;
const CLOCK_MILLISECOND_INDEX: usize = 3;
const CLOCK_MICROSECOND_INDEX: usize = 4;
const CLOCK_NANOSECOND_INDEX: usize = 5;

#[quench_macros::ext(TemporalZonedDateTimeGettersVm)]
impl Vm {
    /// The local fields of an epoch in a zone.
    pub(super) fn zoned_local_fields(
        &mut self,
        p: &ResidualProgram,
        epoch: i128,
        zone: &str,
    ) -> Result<[i32; 9], JsError> {
        zoned_date_time_fields(epoch, zone)
            .ok_or_else(|| self.range_error(p, "Invalid epochNanoseconds".into()))
    }

    /// The receiver's local fields, for the getters that read them.
    fn zoned_local_reading(&mut self, p: &ResidualProgram, this: Value) -> Result<ZonedReading, JsError> {
        let ZonedDateTimeRecord {
            epoch_nanoseconds,
            time_zone,
            calendar,
        } = self.zoned_receiver(p, this)?;
        let fields = self.zoned_local_fields(p, epoch_nanoseconds, &time_zone)?;
        let [year, month, day, ..] = fields;
        Ok(ZonedReading {
            calendar_fields: quench_intl::calendar_fields_from_iso(
                year,
                month as u32,
                day as u32,
                calendar,
            ),
            iso: zoned_iso_date(year, month, day),
            calendar,
            fields,
        })
    }

    /// A getter that answers a number from the receiver's local fields.
    fn zoned_number_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        read: fn(&ZonedReading) -> i32,
    ) -> Result<Value, JsError> {
        let reading = self.zoned_local_reading(p, this)?;
        Ok(Value::number(f64::from(read(&reading))))
    }

    /// A getter that answers a number or `undefined` from the receiver's local fields.
    fn zoned_optional_number_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        read: fn(&ZonedReading) -> Option<i32>,
    ) -> Result<Value, JsError> {
        let reading = self.zoned_local_reading(p, this)?;
        Ok(read(&reading).map_or(Value::UNDEFINED, |value| Value::number(f64::from(value))))
    }

    /// A getter that answers a string or `undefined` from the receiver's local fields.
    fn zoned_text_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        read: fn(&ZonedReading) -> Option<String>,
    ) -> Result<Value, JsError> {
        let reading = self.zoned_local_reading(p, this)?;
        Ok(match read(&reading) {
            Some(text) => self.allocate_string(text.into()),
            None => Value::UNDEFINED,
        })
    }

    pub(super) fn temporal_zoned_date_time_epoch_nanoseconds_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        let ZonedDateTimeRecord { epoch_nanoseconds, .. } = self.zoned_receiver(p, this)?;
        Ok(self.allocate_cell(Cell::bigint(epoch_nanoseconds.into())))
    }

    pub(super) fn temporal_zoned_date_time_epoch_milliseconds_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        let ZonedDateTimeRecord { epoch_nanoseconds, .. } = self.zoned_receiver(p, this)?;
        Ok(Value::number(
            epoch_nanoseconds.div_euclid(i128::from(NANOSECONDS_PER_MILLISECOND)) as f64,
        ))
    }

    pub(super) fn temporal_zoned_date_time_hours_in_day_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        let ZonedDateTimeRecord {
            epoch_nanoseconds,
            time_zone,
            ..
        } = self.zoned_receiver(p, this)?;
        self.zoned_hours_in_day(p, epoch_nanoseconds, &time_zone)
    }

    pub(super) fn temporal_zoned_date_time_offset_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        let ZonedDateTimeRecord {
            epoch_nanoseconds,
            time_zone,
            ..
        } = self.zoned_receiver(p, this)?;
        let offset = timezone_offset_nanoseconds(&time_zone, epoch_nanoseconds)
            .ok_or_else(|| self.range_error(p, "Invalid time-zone offset".into()))?;
        Ok(self.allocate_string(format_offset_nanoseconds(offset).into()))
    }

    pub(super) fn temporal_zoned_date_time_offset_nanoseconds_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        let ZonedDateTimeRecord {
            epoch_nanoseconds,
            time_zone,
            ..
        } = self.zoned_receiver(p, this)?;
        let offset = timezone_offset_nanoseconds(&time_zone, epoch_nanoseconds)
            .ok_or_else(|| self.range_error(p, "Invalid time-zone offset".into()))?;
        Ok(Value::number(offset as f64))
    }

    pub(super) fn temporal_zoned_date_time_time_zone_id_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        let ZonedDateTimeRecord { time_zone, .. } = self.zoned_receiver(p, this)?;
        Ok(self.allocate_string(time_zone.into()))
    }

    pub(super) fn temporal_zoned_date_time_calendar_id_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        let ZonedDateTimeRecord { calendar, .. } = self.zoned_receiver(p, this)?;
        Ok(self.allocate_string(calendar.name().into()))
    }

    pub(super) fn temporal_zoned_date_time_year_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.zoned_number_getter(p, this, |reading| {
            let [year, ..] = reading.fields;
            reading.calendar_fields.as_ref().map_or(year, |fields| fields.year)
        })
    }

    pub(super) fn temporal_zoned_date_time_month_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.zoned_number_getter(p, this, |reading| {
            let [_, month, ..] = reading.fields;
            reading
                .calendar_fields
                .as_ref()
                .map_or(month, |fields| fields.month as i32)
        })
    }

    pub(super) fn temporal_zoned_date_time_month_code_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.zoned_text_getter(p, this, |reading| {
            let [_, month, ..] = reading.fields;
            Some(calendar_month_code(month, reading.calendar_fields.clone()))
        })
    }

    pub(super) fn temporal_zoned_date_time_day_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.zoned_number_getter(p, this, |reading| {
            let [_, _, day, ..] = reading.fields;
            reading
                .calendar_fields
                .as_ref()
                .map_or(day, |fields| fields.day as i32)
        })
    }

    pub(super) fn temporal_zoned_date_time_hour_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.zoned_number_getter(p, this, |reading| clock_fields(reading.fields)[0])
    }

    pub(super) fn temporal_zoned_date_time_minute_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.zoned_number_getter(p, this, |reading| clock_fields(reading.fields)[1])
    }

    pub(super) fn temporal_zoned_date_time_second_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.zoned_number_getter(p, this, |reading| clock_fields(reading.fields)[CLOCK_SECOND_INDEX])
    }

    pub(super) fn temporal_zoned_date_time_millisecond_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.zoned_number_getter(p, this, |reading| clock_fields(reading.fields)[CLOCK_MILLISECOND_INDEX])
    }

    pub(super) fn temporal_zoned_date_time_microsecond_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.zoned_number_getter(p, this, |reading| clock_fields(reading.fields)[CLOCK_MICROSECOND_INDEX])
    }

    pub(super) fn temporal_zoned_date_time_nanosecond_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.zoned_number_getter(p, this, |reading| clock_fields(reading.fields)[CLOCK_NANOSECOND_INDEX])
    }

    pub(super) fn temporal_zoned_date_time_era_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.zoned_text_getter(p, this, |reading| {
            reading
                .calendar_fields
                .as_ref()
                .and_then(|fields| fields.era.clone())
        })
    }

    pub(super) fn temporal_zoned_date_time_era_year_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.zoned_optional_number_getter(p, this, |reading| {
            reading.calendar_fields.as_ref().and_then(|fields| fields.era_year)
        })
    }

    pub(super) fn temporal_zoned_date_time_day_of_week_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.zoned_number_getter(p, this, |reading| {
            i32::try_from(crate::temporal_date::iso_day_of_week(reading.iso)).unwrap_or_default()
        })
    }

    pub(super) fn temporal_zoned_date_time_day_of_year_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.zoned_number_getter(p, this, |reading| {
            i32::try_from(reading.calendar_fields.as_ref().map_or_else(
                || crate::temporal_date::iso_day_of_year(reading.iso),
                |fields| fields.day_of_year,
            ))
            .unwrap_or_default()
        })
    }

    pub(super) fn temporal_zoned_date_time_week_of_year_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.zoned_optional_number_getter(p, this, |reading| {
            crate::temporal_date::temporal_iso_week(reading.iso, reading.calendar)
                .map(|(week, _)| week)
        })
    }

    pub(super) fn temporal_zoned_date_time_year_of_week_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.zoned_optional_number_getter(p, this, |reading| {
            crate::temporal_date::temporal_iso_week(reading.iso, reading.calendar)
                .map(|(_, year)| year)
        })
    }

    pub(super) fn temporal_zoned_date_time_days_in_week_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.zoned_number_getter(p, this, |_| {
            crate::temporal_date::ISO_DAYS_PER_WEEK as i32
        })
    }

    pub(super) fn temporal_zoned_date_time_days_in_month_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.zoned_number_getter(p, this, |reading| {
            let [year, month, ..] = reading.fields;
            reading.calendar_fields.as_ref().map_or_else(
                || crate::temporal_date::iso_days_in_month(year, month).unwrap_or_default(),
                |fields| fields.days_in_month as i32,
            )
        })
    }

    pub(super) fn temporal_zoned_date_time_days_in_year_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.zoned_number_getter(p, this, |reading| {
            let [year, ..] = reading.fields;
            reading.calendar_fields.as_ref().map_or_else(
                || crate::temporal_date::iso_days_in_year(year) as i32,
                |fields| fields.days_in_year as i32,
            )
        })
    }

    pub(super) fn temporal_zoned_date_time_months_in_year_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.zoned_number_getter(p, this, |reading| {
            reading
                .calendar_fields
                .as_ref()
                .map_or(crate::temporal_date::ISO_MONTHS_PER_YEAR, |fields| {
                    fields.months_in_year as i32
                })
        })
    }

    pub(super) fn temporal_zoned_date_time_in_leap_year_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        let reading = self.zoned_local_reading(p, this)?;
        Ok(
            if reading.calendar_fields.map_or_else(
                || crate::temporal_date::iso_is_leap_year(reading.iso.year),
                |fields| fields.is_leap_year,
            ) {
                Value::TRUE
            } else {
                Value::FALSE
            },
        )
    }
}

/// The month code of a ZonedDateTime in its calendar, or its ISO month when the calendar has no
/// fields for the date.
fn calendar_month_code(month: i32, calendar_fields: Option<quench_intl::CalendarDate>) -> String {
    calendar_fields.map_or_else(
        || format!("M{:0width$}", month, width = ISO_MONTH_DIGITS),
        |fields| fields.month_code,
    )
}
