use super::*;

#[quench_macros::ext(TemporalDateGettersVm)]
impl Vm {
    pub(super) fn temporal_plain_date_getter(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
    ) -> Result<Value, JsError> {
        let (year, month, day, calendar) = self.temporal_plain_date_slots(p, this)?;
        let fields = quench_intl::calendar_fields_from_iso(year, month, day, calendar);
        Ok(match native {
            Native::TemporalPlainDateCalendarIdGetter => {
                self.allocate_string(calendar.name().into())
            }
            Native::TemporalPlainDateMonthCodeGetter => self.allocate_string(
                fields
                    .map_or_else(
                        || format!("M{month:0width$}", width = ISO_MONTH_DAY_DIGITS),
                        |fields| fields.month_code,
                    )
                    .into(),
            ),
            Native::TemporalPlainDateEraGetter => fields
                .and_then(|fields| fields.era)
                .map_or(Value::UNDEFINED, |era| self.allocate_string(era.into())),
            Native::TemporalPlainDateDayOfWeekGetter
            | Native::TemporalPlainDateWeekOfYearGetter
            | Native::TemporalPlainDateYearOfWeekGetter
            | Native::TemporalPlainDateDaysInWeekGetter => {
                iso_week_getter(native, IsoDate { year, month, day }, calendar)
            }
            _ => calendar_number_getter(native, IsoDate { year, month, day }, fields),
        })
    }
}

/// Getters that are computed from the ISO week calendar rules.
fn iso_week_getter(native: Native, date: IsoDate, calendar: CalendarId) -> Value {
    match native {
        Native::TemporalPlainDateDayOfWeekGetter => Value::number(f64::from(iso_day_of_week(date))),
        Native::TemporalPlainDateWeekOfYearGetter => temporal_iso_week(date, calendar)
            .map_or(Value::UNDEFINED, |(week, _)| Value::number(f64::from(week))),
        Native::TemporalPlainDateYearOfWeekGetter => temporal_iso_week(date, calendar)
            .map_or(Value::UNDEFINED, |(_, week_year)| {
                Value::number(f64::from(week_year))
            }),
        Native::TemporalPlainDateDaysInWeekGetter => Value::number(ISO_DAYS_PER_WEEK as f64),
        _ => unreachable!("not a Temporal.PlainDate week getter"),
    }
}

/// Numeric getters for the calendar date fields, falling back to the ISO fields.
fn calendar_number_getter(
    native: Native,
    date: IsoDate,
    fields: Option<quench_intl::CalendarDate>,
) -> Value {
    match native {
        Native::TemporalPlainDateYearGetter => Value::number(f64::from(
            fields.as_ref().map_or(date.year, |fields| fields.year),
        )),
        Native::TemporalPlainDateMonthGetter => Value::number(f64::from(
            fields.as_ref().map_or(date.month, |fields| fields.month),
        )),
        Native::TemporalPlainDateDayGetter => Value::number(f64::from(
            fields.as_ref().map_or(date.day, |fields| fields.day),
        )),
        Native::TemporalPlainDateEraYearGetter => fields
            .and_then(|fields| fields.era_year)
            .map_or(Value::UNDEFINED, |year| Value::number(f64::from(year))),
        _ => calendar_span_getter(native, date, fields),
    }
}

/// Numeric getters describing the length of the month and year.
fn calendar_span_getter(
    native: Native,
    date: IsoDate,
    fields: Option<quench_intl::CalendarDate>,
) -> Value {
    match native {
        Native::TemporalPlainDateDaysInMonthGetter => {
            Value::number(f64::from(fields.as_ref().map_or_else(
                || {
                    iso_days_in_month(date.year, date.month as i32)
                        .unwrap_or(LONGEST_ISO_MONTH_DAYS) as u32
                },
                |fields| fields.days_in_month,
            )))
        }
        Native::TemporalPlainDateDayOfYearGetter => Value::number(f64::from(
            fields
                .as_ref()
                .map_or_else(|| iso_day_of_year(date), |fields| fields.day_of_year),
        )),
        Native::TemporalPlainDateDaysInYearGetter => Value::number(f64::from(
            fields
                .as_ref()
                .map_or_else(|| iso_days_in_year(date.year), |fields| fields.days_in_year),
        )),
        _ => calendar_year_getter(native, date, fields),
    }
}

/// Numeric and boolean getters describing the year.
fn calendar_year_getter(
    native: Native,
    date: IsoDate,
    fields: Option<quench_intl::CalendarDate>,
) -> Value {
    match native {
        Native::TemporalPlainDateMonthsInYearGetter => Value::number(f64::from(
            fields
                .as_ref()
                .map_or(ISO_MONTHS_PER_YEAR as u32, |fields| fields.months_in_year),
        )),
        Native::TemporalPlainDateInLeapYearGetter => {
            if fields.map_or_else(|| iso_is_leap_year(date.year), |fields| fields.is_leap_year) {
                Value::TRUE
            } else {
                Value::FALSE
            }
        }
        _ => unreachable!("not a Temporal.PlainDate calendar getter"),
    }
}
