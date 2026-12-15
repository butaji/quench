use super::*;

#[quench_macros::ext(TemporalDateGettersVm)]
impl Vm {
    /// A getter that answers a number, a boolean or `undefined`, read from the ISO date, its
    /// calendar and the calendar fields of that date.
    fn temporal_plain_date_value_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        read: fn(IsoDate, CalendarId, Option<quench_intl::CalendarDate>) -> Value,
    ) -> Result<Value, JsError> {
        let (year, month, day, calendar) = self.temporal_plain_date_slots(p, this)?;
        let fields = quench_intl::calendar_fields_from_iso(year, month, day, calendar);
        Ok(read(IsoDate { year, month, day }, calendar, fields))
    }

    /// A getter that answers a string, or `undefined` when `read` finds none.
    fn temporal_plain_date_text_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        read: fn(IsoDate, CalendarId, Option<quench_intl::CalendarDate>) -> Option<String>,
    ) -> Result<Value, JsError> {
        let (year, month, day, calendar) = self.temporal_plain_date_slots(p, this)?;
        let fields = quench_intl::calendar_fields_from_iso(year, month, day, calendar);
        Ok(match read(IsoDate { year, month, day }, calendar, fields) {
            Some(text) => self.allocate_string(text.into()),
            None => Value::UNDEFINED,
        })
    }

    pub(super) fn temporal_plain_date_calendar_id_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.temporal_plain_date_text_getter(p, this, |_, calendar, _| {
            Some(calendar.name().to_owned())
        })
    }

    pub(super) fn temporal_plain_date_year_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.temporal_plain_date_value_getter(p, this, |date, _, fields| {
            Value::number(f64::from(fields.as_ref().map_or(date.year, |fields| fields.year)))
        })
    }

    pub(super) fn temporal_plain_date_month_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.temporal_plain_date_value_getter(p, this, |date, _, fields| {
            Value::number(f64::from(fields.as_ref().map_or(date.month, |fields| fields.month)))
        })
    }

    pub(super) fn temporal_plain_date_month_code_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.temporal_plain_date_text_getter(p, this, |date, _, fields| {
            Some(fields.map_or_else(
                || format!("M{:0width$}", date.month, width = ISO_MONTH_DAY_DIGITS),
                |fields| fields.month_code,
            ))
        })
    }

    pub(super) fn temporal_plain_date_day_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.temporal_plain_date_value_getter(p, this, |date, _, fields| {
            Value::number(f64::from(fields.as_ref().map_or(date.day, |fields| fields.day)))
        })
    }

    pub(super) fn temporal_plain_date_era_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.temporal_plain_date_text_getter(p, this, |_, _, fields| {
            fields.and_then(|fields| fields.era).map(|era| era.to_owned())
        })
    }

    pub(super) fn temporal_plain_date_era_year_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.temporal_plain_date_value_getter(p, this, |_, _, fields| {
            fields
                .and_then(|fields| fields.era_year)
                .map_or(Value::UNDEFINED, |year| Value::number(f64::from(year)))
        })
    }

    pub(super) fn temporal_plain_date_day_of_week_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.temporal_plain_date_value_getter(p, this, |date, _, _| {
            Value::number(f64::from(iso_day_of_week(date)))
        })
    }

    pub(super) fn temporal_plain_date_day_of_year_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.temporal_plain_date_value_getter(p, this, |date, _, fields| {
            Value::number(f64::from(
                fields.as_ref().map_or_else(|| iso_day_of_year(date), |fields| fields.day_of_year),
            ))
        })
    }

    pub(super) fn temporal_plain_date_week_of_year_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.temporal_plain_date_value_getter(p, this, |date, calendar, _| {
            temporal_iso_week(date, calendar)
                .map_or(Value::UNDEFINED, |(week, _)| Value::number(f64::from(week)))
        })
    }

    pub(super) fn temporal_plain_date_year_of_week_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.temporal_plain_date_value_getter(p, this, |date, calendar, _| {
            temporal_iso_week(date, calendar)
                .map_or(Value::UNDEFINED, |(_, week_year)| Value::number(f64::from(week_year)))
        })
    }

    pub(super) fn temporal_plain_date_days_in_week_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.temporal_plain_date_value_getter(p, this, |_, _, _| {
            Value::number(ISO_DAYS_PER_WEEK as f64)
        })
    }

    pub(super) fn temporal_plain_date_days_in_month_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.temporal_plain_date_value_getter(p, this, |date, _, fields| {
            Value::number(f64::from(fields.as_ref().map_or_else(
                || {
                    iso_days_in_month(date.year, date.month as i32).unwrap_or(LONGEST_ISO_MONTH_DAYS)
                        as u32
                },
                |fields| fields.days_in_month,
            )))
        })
    }

    pub(super) fn temporal_plain_date_days_in_year_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.temporal_plain_date_value_getter(p, this, |date, _, fields| {
            Value::number(f64::from(fields.as_ref().map_or_else(
                || iso_days_in_year(date.year),
                |fields| fields.days_in_year,
            )))
        })
    }

    pub(super) fn temporal_plain_date_months_in_year_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.temporal_plain_date_value_getter(p, this, |_, _, fields| {
            Value::number(f64::from(
                fields
                    .as_ref()
                    .map_or(ISO_MONTHS_PER_YEAR as u32, |fields| fields.months_in_year),
            ))
        })
    }

    pub(super) fn temporal_plain_date_in_leap_year_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.temporal_plain_date_value_getter(p, this, |date, _, fields| {
            if fields.map_or_else(|| quench_temporal::is_leap_year(date.year), |fields| fields.is_leap_year) {
                Value::TRUE
            } else {
                Value::FALSE
            }
        })
    }
}
