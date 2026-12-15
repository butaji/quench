use super::*;
use quench_temporal::Overflow;

#[quench_macros::ext(TemporalPlainYearMonthWithVm)]
impl Vm {
    fn temporal_plain_year_month_with(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
        year: i32,
        month: u32,
        month_code: String,
        calendar: CalendarId,
    ) -> Result<Value, JsError> {
        let changes = args.first().copied().unwrap_or(Value::UNDEFINED);
        self.validate_with_bag(p, changes)?;
        let changes = self.read_fields(p, changes, calendar, YEAR_MONTH_WITH_FIELDS)?;
        let changed_month = changes.int(BagField::Month);
        if changed_month.is_some_and(|month| month <= 0) {
            return Err(self.range_error(p, "Invalid PlainYearMonth".into()));
        }
        let overflow =
            self.plain_date_overflow(p, args.get(1).copied().unwrap_or(Value::UNDEFINED))?;
        if changes.is_empty() {
            return Err(self.type_error(p, "Invalid fields".into()));
        }
        let (resolved_year, changed_code) =
            self.resolve_with(p, calendar, (year, Some(month_code.as_str())), &changes)?;
        let changed_code = changed_code
            .map(|code| self.parse_plain_date_month_code(p, &code, calendar, resolved_year, overflow))
            .transpose()?;
        let month = self.resolve_changed_month(p, month, changed_month, changed_code)?;
        self.year_month_with_date(p, resolved_year, month, calendar, overflow)
    }

    /// The PlainYearMonth a `with` names: the calendar's year and month, on its reference day.
    fn year_month_with_date(
        &mut self,
        p: &ResidualProgram,
        year: i32,
        month: i32,
        calendar: CalendarId,
        overflow: Overflow,
    ) -> Result<Value, JsError> {
        let date = quench_intl::calendar_date_to_iso_with_overflow(
            year,
            month as u32,
            1,
            calendar,
            overflow,
        )
        .ok_or_else(|| self.range_error(p, "Invalid PlainYearMonth".into()))?;
        let constructor = self.native_value(Native::TemporalPlainYearMonth);
        self.make_plain_year_month(p, constructor, date.0, date.1, calendar, date.2)
    }

    /// The month a `with` settles on, from the month it changes to and the monthCode it names.
    fn resolve_changed_month(
        &mut self,
        p: &ResidualProgram,
        month: u32,
        changed_month: Option<i32>,
        changed_code: Option<i32>,
    ) -> Result<i32, JsError> {
        match (changed_month, changed_code) {
            (Some(month), Some(code)) if month != code => {
                Err(self.range_error(p, "Conflicting month fields".into()))
            }
            (Some(month), _) => Ok(month),
            (None, Some(code)) => Ok(code),
            (None, None) => Ok(month as i32),
        }
    }
}
