use super::*;
use quench_temporal::Overflow;

/// The fields a PlainMonthDay `with` argument changes, as read from it.
struct MonthDayChanges {
    day: i32,
    day_undefined: bool,
    month: Option<i32>,
    month_code: Option<i32>,
    month_code_value: Value,
    year: i32,
    year_undefined: bool,
    overflow: Overflow,
}

#[quench_macros::ext(TemporalPlainMonthDayWithVm)]
impl Vm {
    fn temporal_plain_month_day_with(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
        original_month: u32,
        original_day: u32,
        calendar: CalendarId,
        reference_year: i32,
    ) -> Result<Value, JsError> {
        let changes = args.first().copied().unwrap_or(Value::UNDEFINED);
        self.validate_temporal_with_fields(p, changes)?;
        let original_calendar_fields = self.original_month_day_fields(
            p,
            (original_month, original_day),
            reference_year,
            calendar,
        )?;
        let fields = self.read_month_day_changes(
            p,
            changes,
            args.get(1).copied().unwrap_or(Value::UNDEFINED),
            calendar,
            (original_day, reference_year),
            original_calendar_fields.as_ref(),
        )?;
        if fields.month.is_none()
            && fields.month_code.is_none()
            && fields.year_undefined
            && fields.day_undefined
        {
            return Err(self.type_error(p, "Invalid fields".into()));
        }
        match original_calendar_fields {
            Some(original_fields) => {
                self.month_day_with_non_iso(p, fields, original_fields, calendar)
            }
            None => self.month_day_with_iso(p, fields, original_month, calendar, reference_year),
        }
    }

    /// The calendar fields of the PlainMonthDay a `with` starts from, where its calendar is not ISO.
    fn original_month_day_fields(
        &mut self,
        p: &ResidualProgram,
        (original_month, original_day): (u32, u32),
        reference_year: i32,
        calendar: CalendarId,
    ) -> Result<Option<quench_intl::CalendarDate>, JsError> {
        if calendar == CalendarId::Iso8601 {
            return Ok(None);
        }
        quench_intl::calendar_fields_from_iso(
            reference_year,
            original_month,
            original_day,
            calendar,
        )
        .ok_or_else(|| self.range_error(p, "Invalid PlainMonthDay".into()))
        .map(Some)
    }

    /// Reads the fields a PlainMonthDay `with` argument changes, in the order the spec reads them.
    /// Reads the fields a PlainMonthDay `with` argument changes, in the order the spec reads them.
    fn read_month_day_changes(
        &mut self,
        p: &ResidualProgram,
        changes: Value,
        options: Value,
        calendar: CalendarId,
        (original_day, reference_year): (u32, i32),
        original_fields: Option<&quench_intl::CalendarDate>,
    ) -> Result<MonthDayChanges, JsError> {
        let (day, day_value) = self.read_change_day(p, changes, original_fields, original_day)?;
        let (month, month_code_value, month_code_text) =
            self.read_change_month(p, changes, calendar)?;
        let year_atom = self.intern_atom("year");
        let year_value = self.get_property(p, changes, year_atom)?;
        let year = if year_value.is_undefined() {
            reference_year
        } else {
            self.plain_date_integer(p, year_value)?
        };
        let overflow = self.plain_date_overflow(p, options)?;
        let month_code = month_code_text
            .map(|code| {
                crate::temporal_date::parse_iso_month_code(&code)
                    .ok_or_else(|| self.range_error(p, "Invalid monthCode".into()))
            })
            .transpose()?;
        Ok(MonthDayChanges {
            day,
            day_undefined: day_value.is_undefined(),
            month,
            month_code,
            month_code_value,
            year,
            year_undefined: year_value.is_undefined(),
            overflow,
        })
    }

    /// The month and monthCode a `with` argument changes: the month number, the monthCode value
    /// and its text.
    fn read_change_month(
        &mut self,
        p: &ResidualProgram,
        changes: Value,
        calendar: CalendarId,
    ) -> Result<(Option<i32>, Value, Option<String>), JsError> {
        let month_atom = self.intern_atom("month");
        let month_value = self.get_property(p, changes, month_atom)?;
        let month = self.plain_date_optional_integer(p, month_value)?;
        let month_code_atom = self.intern_atom("monthCode");
        let month_code_value = self.get_property(p, changes, month_code_atom)?;
        let month_code_text = if month_code_value.is_undefined() {
            None
        } else {
            Some(self.to_string(p, month_code_value)?)
        };
        if calendar != CalendarId::Iso8601 && month.is_some() && month_code_text.is_none() {
            return Err(self.type_error(p, "Missing monthCode".into()));
        }
        Ok((month, month_code_value, month_code_text))
    }

    /// The day a `with` argument names, or the original day when it names none.
    fn read_change_day(
        &mut self,
        p: &ResidualProgram,
        changes: Value,
        original_fields: Option<&quench_intl::CalendarDate>,
        original_day: u32,
    ) -> Result<(i32, Value), JsError> {
        let day_atom = self.intern_atom("day");
        let day_value = self.get_property(p, changes, day_atom)?;
        let day = if day_value.is_undefined() {
            original_fields.map_or(original_day as i32, |fields| fields.day as i32)
        } else {
            self.plain_date_integer(p, day_value)?
        };
        if day < 1 {
            return Err(self.range_error(p, "Invalid PlainMonthDay".into()));
        }
        Ok((day, day_value))
    }

    /// A `with` on a non-ISO PlainMonthDay, which resolves its month through the calendar.
    fn month_day_with_non_iso(
        &mut self,
        p: &ResidualProgram,
        changes: MonthDayChanges,
        original_fields: quench_intl::CalendarDate,
        calendar: CalendarId,
    ) -> Result<Value, JsError> {
        let month_code = if changes.month_code_value.is_undefined() {
            original_fields.month_code
        } else {
            self.to_string(p, changes.month_code_value)?
        };
        let calendar_year = if changes.year_undefined {
            original_fields.year
        } else {
            changes.year
        };
        let ordinal = quench_intl::calendar_month_from_code(calendar_year, &month_code, calendar)
            .ok_or_else(|| self.range_error(p, "Invalid monthCode".into()))?;
        if changes.month.is_some_and(|month| month != ordinal as i32) {
            return Err(self.range_error(p, "Conflicting month fields".into()));
        }
        if changes.year_undefined {
            self.with_reference_date(p, changes, &month_code, calendar)
        } else {
            self.with_calendar_date(p, changes, ordinal, calendar)
        }
    }

    /// A `with` that names a year: its month and day are the calendar's date in that year.
    fn with_calendar_date(
        &mut self,
        p: &ResidualProgram,
        changes: MonthDayChanges,
        ordinal: u32,
        calendar: CalendarId,
    ) -> Result<Value, JsError> {
        let date = quench_intl::calendar_date_to_iso_with_overflow(
            changes.year,
            ordinal,
            changes.day as u32,
            calendar,
            changes.overflow,
        )
        .ok_or_else(|| self.range_error(p, "Invalid PlainMonthDay".into()))?;
        let constructor = self.native_value(Native::TemporalPlainMonthDay);
        self.make_plain_month_day_from_iso_date(p, constructor, date, calendar, changes.overflow)
    }

    /// A `with` that keeps the reference year: its month and day are the monthCode's reference date.
    fn with_reference_date(
        &mut self,
        p: &ResidualProgram,
        changes: MonthDayChanges,
        month_code: &str,
        calendar: CalendarId,
    ) -> Result<Value, JsError> {
        let reference = quench_intl::calendar_reference_date_from_code(
            month_code,
            changes.day as u32,
            calendar,
            changes.overflow,
        )
        .ok_or_else(|| self.range_error(p, "Invalid PlainMonthDay".into()))?;
        let constructor = self.native_value(Native::TemporalPlainMonthDay);
        self.make_plain_month_day(
            p,
            constructor,
            reference.1,
            reference.2,
            calendar,
            reference.0,
        )
    }

    /// A `with` on an ISO PlainMonthDay, which checks the changed month and day against the ISO
    /// calendar.
    fn month_day_with_iso(
        &mut self,
        p: &ResidualProgram,
        changes: MonthDayChanges,
        original_month: u32,
        calendar: CalendarId,
        reference_year: i32,
    ) -> Result<Value, JsError> {
        let month = self.iso_month_for_change(p, &changes, original_month)?;
        let days_in_month = iso_days_in_month(changes.year, month)
            .ok_or_else(|| self.range_error(p, "Invalid PlainMonthDay".into()))?;
        let day = if changes.overflow == Overflow::Constrain {
            changes.day.min(days_in_month)
        } else {
            if changes.day > days_in_month {
                return Err(self.range_error(p, "Invalid PlainMonthDay".into()));
            }
            changes.day
        };
        let constructor = self.native_value(Native::TemporalPlainMonthDay);
        let calendar = self.allocate_string(calendar.name().into());
        let args = [
            Value::number(f64::from(month)),
            Value::number(f64::from(day)),
            calendar,
            Value::number(f64::from(reference_year)),
        ];
        self.temporal_plain_month_day_construct(p, &args, constructor)
    }

    /// The ISO month a `with` on an ISO PlainMonthDay resolves to, from the month and monthCode it
    /// names, constrained to the year's months when the overflow option asks for it.
    fn iso_month_for_change(
        &mut self,
        p: &ResidualProgram,
        changes: &MonthDayChanges,
        original_month: u32,
    ) -> Result<i32, JsError> {
        let month = match (changes.month, changes.month_code) {
            (Some(month), Some(code)) if month != code => {
                return Err(self.range_error(p, "Conflicting month fields".into()));
            }
            (Some(month), _) => month,
            (None, Some(code)) => code,
            (None, None) => original_month as i32,
        };
        if month <= 0 {
            return Err(self.range_error(p, "Invalid PlainMonthDay".into()));
        }
        Ok(if changes.overflow == Overflow::Constrain {
            month.min(crate::temporal_date::ISO_MONTHS_PER_YEAR)
        } else {
            month
        })
    }
}
