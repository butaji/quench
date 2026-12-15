use super::*;
use quench_temporal::Overflow;

#[quench_macros::ext(TemporalPlainYearMonthFromVm)]
impl Vm {
    fn temporal_plain_year_month_from(
        &mut self,
        p: &ResidualProgram,
        constructor: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let value = args.first().copied().unwrap_or(Value::UNDEFINED);
        let options = args.get(1).copied().unwrap_or(Value::UNDEFINED);
        if let Some(Cell::TemporalPlainYearMonth {
            year,
            month,
            calendar,
            reference_iso_day,
            ..
        }) = self.heap_reads().get(value)
        {
            let (year, month, calendar, day) =
                (*year, *month, calendar.to_string(), *reference_iso_day);
            let _ = self.plain_date_overflow(p, options)?;
            return self.make_plain_year_month(p, constructor, year, month, calendar, day);
        }
        if let Some(text) = self.heap_reads().string(value) {
            let text = text.host_string().to_owned();
            let (date, calendar) = parse_plain_year_month_string(self, p, &text)?;
            let _ = self.plain_date_overflow(p, options)?;
            let reference = self.year_month_string_reference(p, date, &calendar)?;
            return self.make_plain_year_month(
                p,
                constructor,
                reference.0,
                reference.1,
                calendar,
                reference.2,
            );
        }
        self.temporal_plain_year_month_from_bag(p, constructor, value, options)
    }

    /// The reference date of a PlainYearMonth string, from the date the string gives.
    fn year_month_string_reference(
        &mut self,
        p: &ResidualProgram,
        date: crate::temporal_date::IsoDate,
        calendar: &str,
    ) -> Result<(i32, u32, u32), JsError> {
        if calendar == "iso8601" {
            return Ok((date.year, date.month, DEFAULT_REFERENCE_ISO_DAY));
        }
        quench_intl::calendar_fields_from_iso(date.year, date.month, date.day, calendar)
            .and_then(|fields| {
                quench_intl::calendar_year_month_reference_date(
                    fields.year,
                    fields.month,
                    calendar,
                    Overflow::Constrain,
                )
            })
            .ok_or_else(|| self.range_error(p, "Invalid PlainYearMonth".into()))
    }

    fn temporal_plain_year_month_from_bag(
        &mut self,
        p: &ResidualProgram,
        constructor: Value,
        bag: Value,
        options: Value,
    ) -> Result<Value, JsError> {
        if !self.is_object_like(bag) {
            return Err(self.type_error(p, "Invalid PlainYearMonth".into()));
        }
        let calendar_atom = self.intern_atom("calendar");
        let calendar_value = self.get_property(p, bag, calendar_atom)?;
        let calendar = self.temporal_calendar_property(p, calendar_value)?;
        let (era, era_year) = self.read_calendar_era_fields(p, bag, &calendar)?;
        let month_atom = self.intern_atom("month");
        let month_value = self.get_property(p, bag, month_atom)?;
        let month = self.plain_date_optional_integer(p, month_value)?;
        let month_code_atom = self.intern_atom("monthCode");
        let month_code_value = self.get_property(p, bag, month_code_atom)?;
        let month_code = self.plain_date_time_month_code_from_value(p, month_code_value)?;
        let year_atom = self.intern_atom("year");
        let year_value = self.get_property(p, bag, year_atom)?;
        let year = self.plain_date_optional_integer(p, year_value)?;
        let overflow = self.plain_date_overflow(p, options)?;
        let year = self.resolve_calendar_year(p, &calendar, year, era.as_deref(), era_year)?;
        let month =
            self.bag_year_month_month(p, (month, month_code), (&calendar, year, overflow))?;
        let iso = quench_intl::calendar_year_month_reference_date(
            year,
            month as u32,
            &calendar,
            overflow,
        )
        .ok_or_else(|| self.range_error(p, "Invalid PlainYearMonth".into()))?;
        self.make_plain_year_month(p, constructor, iso.0, iso.1, calendar, iso.2)
    }

    /// The month of a property bag, from its month and its calendarized monthCode.
    fn bag_year_month_month(
        &mut self,
        p: &ResidualProgram,
        (month, month_code): (Option<i32>, Option<i32>),
        (calendar, year, overflow): (&str, i32, Overflow),
    ) -> Result<i32, JsError> {
        let month_code = month_code
            .map(|code| self.calendarized_month_code(p, code, calendar, year, overflow))
            .transpose()?;
        let month = self.temporal_month(p, month, month_code)?;
        if month <= 0 {
            return Err(self.range_error(p, "Invalid PlainYearMonth".into()));
        }
        Ok(month)
    }
}
