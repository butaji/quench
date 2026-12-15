use super::*;

#[quench_macros::ext(TemporalDateTimeGettersVm)]
impl Vm {
    pub(super) fn temporal_plain_date_time_getter(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
    ) -> Result<Value, JsError> {
        let (date, time, calendar) = self.temporal_plain_date_time_slots(p, this)?;
        if let Some(index) = time_getter_index(native) {
            return Ok(Value::number(f64::from(time[index])));
        }
        let fields =
            quench_intl::calendar_fields_from_iso(date.year, date.month, date.day, calendar);
        Ok(match native {
            Native::TemporalPlainDateTimeCalendarIdGetter => {
                self.allocate_string(calendar.name().into())
            }
            Native::TemporalPlainDateTimeMonthCodeGetter => self.allocate_string(
                fields
                    .map_or_else(
                        || format!("M{:0width$}", date.month, width = MONTH_CODE_DIGITS),
                        |fields| fields.month_code,
                    )
                    .into(),
            ),
            Native::TemporalPlainDateTimeEraGetter => fields
                .and_then(|fields| fields.era)
                .map_or(Value::UNDEFINED, |era| self.allocate_string(era.into())),
            _ => date_time_calendar_getter(native, date, calendar, fields),
        })
    }
}

/// The index in the time fields of a time getter, or `None` for other getters.
fn time_getter_index(native: Native) -> Option<usize> {
    match native {
        Native::TemporalPlainDateTimeHourGetter => Some(0),
        Native::TemporalPlainDateTimeMinuteGetter => Some(1),
        Native::TemporalPlainDateTimeSecondGetter => Some(SECOND_FIELD),
        Native::TemporalPlainDateTimeMillisecondGetter => Some(MILLISECOND_FIELD),
        Native::TemporalPlainDateTimeMicrosecondGetter => Some(MICROSECOND_FIELD),
        Native::TemporalPlainDateTimeNanosecondGetter => Some(NANOSECOND_FIELD),
        _ => None,
    }
}

/// Numeric getters for the calendar date fields, falling back to the ISO fields.
fn date_time_calendar_getter(
    native: Native,
    date: IsoDate,
    calendar: CalendarId,
    fields: Option<quench_intl::CalendarDate>,
) -> Value {
    match native {
        Native::TemporalPlainDateTimeYearGetter => Value::number(f64::from(
            fields.as_ref().map_or(date.year, |fields| fields.year),
        )),
        Native::TemporalPlainDateTimeMonthGetter => Value::number(f64::from(
            fields.as_ref().map_or(date.month, |fields| fields.month),
        )),
        Native::TemporalPlainDateTimeDayGetter => Value::number(f64::from(
            fields.as_ref().map_or(date.day, |fields| fields.day),
        )),
        Native::TemporalPlainDateTimeEraYearGetter => fields
            .and_then(|fields| fields.era_year)
            .map_or(Value::UNDEFINED, |year| Value::number(f64::from(year))),
        Native::TemporalPlainDateTimeDayOfYearGetter => Value::number(f64::from(
            fields
                .as_ref()
                .map_or_else(|| iso_day_of_year(date), |fields| fields.day_of_year),
        )),
        _ => date_time_span_getter(native, date, calendar, fields),
    }
}

/// Numeric and boolean getters describing the length of the month and year.
fn date_time_span_getter(
    native: Native,
    date: IsoDate,
    calendar: CalendarId,
    fields: Option<quench_intl::CalendarDate>,
) -> Value {
    match native {
        Native::TemporalPlainDateTimeDaysInMonthGetter => {
            Value::number(f64::from(fields.as_ref().map_or_else(
                || {
                    iso_days_in_month(date.year, date.month as i32)
                        .unwrap_or(LONGEST_ISO_MONTH_DAYS) as u32
                },
                |fields| fields.days_in_month,
            )))
        }
        Native::TemporalPlainDateTimeDaysInYearGetter => Value::number(f64::from(
            fields
                .as_ref()
                .map_or_else(|| iso_days_in_year(date.year), |fields| fields.days_in_year),
        )),
        Native::TemporalPlainDateTimeMonthsInYearGetter => Value::number(f64::from(
            fields
                .as_ref()
                .map_or(crate::temporal_date::ISO_MONTHS_PER_YEAR as u32, |fields| {
                    fields.months_in_year
                }),
        )),
        Native::TemporalPlainDateTimeInLeapYearGetter => {
            if fields.map_or_else(|| iso_is_leap_year(date.year), |fields| fields.is_leap_year) {
                Value::TRUE
            } else {
                Value::FALSE
            }
        }
        _ => date_time_week_getter(native, date, calendar),
    }
}

/// Getters computed from the ISO week calendar rules.
fn date_time_week_getter(native: Native, date: IsoDate, calendar: CalendarId) -> Value {
    match native {
        Native::TemporalPlainDateTimeDayOfWeekGetter => {
            Value::number(f64::from(iso_day_of_week(date)))
        }
        Native::TemporalPlainDateTimeWeekOfYearGetter => temporal_iso_week(date, calendar)
            .map_or(Value::UNDEFINED, |(week, _)| Value::number(f64::from(week))),
        Native::TemporalPlainDateTimeYearOfWeekGetter => temporal_iso_week(date, calendar)
            .map_or(Value::UNDEFINED, |(_, week_year)| {
                Value::number(f64::from(week_year))
            }),
        Native::TemporalPlainDateTimeDaysInWeekGetter => {
            Value::number(crate::temporal_date::ISO_DAYS_PER_WEEK as f64)
        }
        _ => unreachable!("not a Temporal.PlainDateTime week getter"),
    }
}
