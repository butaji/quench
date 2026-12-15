use super::*;

#[quench_macros::ext(TemporalDateTimeGettersVm)]
impl Vm {
    /// A getter that answers a number, a boolean or `undefined`, read from the date-time, its
    /// time fields, its calendar and the calendar fields of its date.
    fn temporal_plain_date_time_value_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        read: fn(IsoDate, [u32; 6], CalendarId, Option<quench_intl::CalendarDate>) -> Value,
    ) -> Result<Value, JsError> {
        let (date, time, calendar) = self.temporal_plain_date_time_slots(p, this)?;
        let fields = quench_intl::calendar_fields_from_iso(date.year, date.month, date.day, calendar);
        Ok(read(date, time, calendar, fields))
    }

    /// A getter that answers a string, or `undefined` when `read` finds none.
    fn temporal_plain_date_time_text_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        read: fn(IsoDate, CalendarId, Option<quench_intl::CalendarDate>) -> Option<String>,
    ) -> Result<Value, JsError> {
        let (date, _, calendar) = self.temporal_plain_date_time_slots(p, this)?;
        let fields = quench_intl::calendar_fields_from_iso(date.year, date.month, date.day, calendar);
        Ok(match read(date, calendar, fields) {
            Some(text) => self.allocate_string(text.into()),
            None => Value::UNDEFINED,
        })
    }

    pub(super) fn temporal_plain_date_time_calendar_id_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.temporal_plain_date_time_text_getter(p, this, |_, calendar, _| {
            Some(calendar.name().to_owned())
        })
    }

    pub(super) fn temporal_plain_date_time_month_code_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.temporal_plain_date_time_text_getter(p, this, |date, _, fields| {
            Some(fields.map_or_else(
                || format!("M{:0width$}", date.month, width = MONTH_CODE_DIGITS),
                |fields| fields.month_code,
            ))
        })
    }

    pub(super) fn temporal_plain_date_time_era_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.temporal_plain_date_time_text_getter(p, this, |_, _, fields| {
            fields.and_then(|fields| fields.era).map(|era| era.to_owned())
        })
    }

    pub(super) fn temporal_plain_date_time_year_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.temporal_plain_date_time_value_getter(p, this, |date, _, _, fields| {
            Value::number(f64::from(fields.as_ref().map_or(date.year, |fields| fields.year)))
        })
    }

    pub(super) fn temporal_plain_date_time_month_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.temporal_plain_date_time_value_getter(p, this, |date, _, _, fields| {
            Value::number(f64::from(fields.as_ref().map_or(date.month, |fields| fields.month)))
        })
    }

    pub(super) fn temporal_plain_date_time_day_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.temporal_plain_date_time_value_getter(p, this, |date, _, _, fields| {
            Value::number(f64::from(fields.as_ref().map_or(date.day, |fields| fields.day)))
        })
    }

    pub(super) fn temporal_plain_date_time_era_year_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.temporal_plain_date_time_value_getter(p, this, |_, _, _, fields| {
            fields
                .and_then(|fields| fields.era_year)
                .map_or(Value::UNDEFINED, |year| Value::number(f64::from(year)))
        })
    }

    pub(super) fn temporal_plain_date_time_day_of_week_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.temporal_plain_date_time_value_getter(p, this, |date, _, _, _| {
            Value::number(f64::from(iso_day_of_week(date)))
        })
    }

    pub(super) fn temporal_plain_date_time_day_of_year_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.temporal_plain_date_time_value_getter(p, this, |date, _, _, fields| {
            Value::number(f64::from(
                fields.as_ref().map_or_else(|| iso_day_of_year(date), |fields| fields.day_of_year),
            ))
        })
    }

    pub(super) fn temporal_plain_date_time_week_of_year_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.temporal_plain_date_time_value_getter(p, this, |date, _, calendar, _| {
            temporal_iso_week(date, calendar)
                .map_or(Value::UNDEFINED, |(week, _)| Value::number(f64::from(week)))
        })
    }

    pub(super) fn temporal_plain_date_time_year_of_week_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.temporal_plain_date_time_value_getter(p, this, |date, _, calendar, _| {
            temporal_iso_week(date, calendar)
                .map_or(Value::UNDEFINED, |(_, week_year)| Value::number(f64::from(week_year)))
        })
    }

    pub(super) fn temporal_plain_date_time_days_in_week_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.temporal_plain_date_time_value_getter(p, this, |_, _, _, _| {
            Value::number(crate::temporal_date::ISO_DAYS_PER_WEEK as f64)
        })
    }

    pub(super) fn temporal_plain_date_time_days_in_month_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.temporal_plain_date_time_value_getter(p, this, |date, _, _, fields| {
            Value::number(f64::from(fields.as_ref().map_or_else(
                || {
                    iso_days_in_month(date.year, date.month as i32).unwrap_or(LONGEST_ISO_MONTH_DAYS)
                        as u32
                },
                |fields| fields.days_in_month,
            )))
        })
    }

    pub(super) fn temporal_plain_date_time_days_in_year_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.temporal_plain_date_time_value_getter(p, this, |date, _, _, fields| {
            Value::number(f64::from(fields.as_ref().map_or_else(
                || iso_days_in_year(date.year),
                |fields| fields.days_in_year,
            )))
        })
    }

    pub(super) fn temporal_plain_date_time_months_in_year_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.temporal_plain_date_time_value_getter(p, this, |_, _, _, fields| {
            Value::number(f64::from(fields.as_ref().map_or(
                crate::temporal_date::ISO_MONTHS_PER_YEAR as u32,
                |fields| fields.months_in_year,
            )))
        })
    }

    pub(super) fn temporal_plain_date_time_in_leap_year_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.temporal_plain_date_time_value_getter(p, this, |date, _, _, fields| {
            if fields.map_or_else(|| quench_temporal::is_leap_year(date.year), |fields| fields.is_leap_year) {
                Value::TRUE
            } else {
                Value::FALSE
            }
        })
    }

    pub(super) fn temporal_plain_date_time_hour_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.temporal_plain_date_time_value_getter(p, this, |_, time, _, _| {
            Value::number(f64::from(time[0]))
        })
    }

    pub(super) fn temporal_plain_date_time_minute_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.temporal_plain_date_time_value_getter(p, this, |_, time, _, _| {
            Value::number(f64::from(time[1]))
        })
    }

    pub(super) fn temporal_plain_date_time_second_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.temporal_plain_date_time_value_getter(p, this, |_, time, _, _| {
            Value::number(f64::from(time[SECOND_FIELD]))
        })
    }

    pub(super) fn temporal_plain_date_time_millisecond_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.temporal_plain_date_time_value_getter(p, this, |_, time, _, _| {
            Value::number(f64::from(time[MILLISECOND_FIELD]))
        })
    }

    pub(super) fn temporal_plain_date_time_microsecond_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.temporal_plain_date_time_value_getter(p, this, |_, time, _, _| {
            Value::number(f64::from(time[MICROSECOND_FIELD]))
        })
    }

    pub(super) fn temporal_plain_date_time_nanosecond_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.temporal_plain_date_time_value_getter(p, this, |_, time, _, _| {
            Value::number(f64::from(time[NANOSECOND_FIELD]))
        })
    }
}
