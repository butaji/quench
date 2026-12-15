use super::*;
use crate::option_read::read_option;
use quench_temporal::Overflow;

/// The fields a PlainYearMonth property bag reads, in the order the spec reads them.
const YEAR_MONTH_BAG_FIELDS: BagSpec = &[
    (BagField::Era, BagConversion::Text),
    (BagField::EraYear, BagConversion::Integer),
    (BagField::Month, BagConversion::Integer),
    (BagField::MonthCode, BagConversion::MonthCode),
    (BagField::Year, BagConversion::Integer),
];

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
            let (year, month, calendar, day) = (*year, *month, *calendar, *reference_iso_day);
            let _ = self.plain_date_overflow(p, options)?;
            return self.make_plain_year_month(p, constructor, year, month, calendar, day);
        }
        if let Some(text) = self.heap_reads().string(value) {
            let text = text.host_string().to_owned();
            let (date, calendar) = parse_plain_year_month_string(self, p, &text)?;
            let _ = self.plain_date_overflow(p, options)?;
            let reference = self.year_month_string_reference(p, date, calendar)?;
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
        calendar: CalendarId,
    ) -> Result<(i32, u32, u32), JsError> {
        if calendar == CalendarId::Iso8601 {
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
        let calendar_value = read_option(self, p, bag, "calendar")?;
        let calendar = self.temporal_calendar_property(p, calendar_value)?;
        let fields = self.read_fields(p, bag, calendar, YEAR_MONTH_BAG_FIELDS)?;
        let overflow = self.plain_date_overflow(p, options)?;
        let year = self.resolve_calendar_year(
            p,
            calendar,
            fields.int(BagField::Year),
            fields.text(BagField::Era),
            fields.int(BagField::EraYear),
        )?;
        let month = self.bag_year_month_month(
            p,
            (fields.int(BagField::Month), fields.code(BagField::MonthCode)),
            (calendar, year, overflow),
        )?;
        let iso =
            quench_intl::calendar_year_month_reference_date(year, month as u32, calendar, overflow)
                .ok_or_else(|| self.range_error(p, "Invalid PlainYearMonth".into()))?;
        self.make_plain_year_month(p, constructor, iso.0, iso.1, calendar, iso.2)
    }

    /// The month of a property bag, from its month and its calendarized monthCode.
    fn bag_year_month_month(
        &mut self,
        p: &ResidualProgram,
        (month, month_code): (Option<i32>, Option<i32>),
        (calendar, year, overflow): (CalendarId, i32, Overflow),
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
