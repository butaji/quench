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
        let (changed_year, changed_month, changed_code, era, era_year) =
            self.temporal_plain_year_month_change_fields(p, changes, calendar)?;
        if changed_month.is_some_and(|month| month <= 0) {
            return Err(self.range_error(p, "Invalid PlainYearMonth".into()));
        }
        let overflow =
            self.plain_date_overflow(p, args.get(1).copied().unwrap_or(Value::UNDEFINED))?;
        let has_changes = changed_year.is_some()
            || changed_month.is_some()
            || changed_code.is_some()
            || era.is_some()
            || era_year.is_some();
        if !has_changes {
            return Err(self.type_error(p, "Invalid fields".into()));
        }
        let resolved_year =
            self.resolve_changed_year(p, calendar, year, changed_year, era.as_deref(), era_year)?;
        let changed_code = self.settled_month_code(
            p,
            (changed_code, month_code),
            (changed_month.is_some(), resolved_year != year),
            (resolved_year, calendar, overflow),
        )?;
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

    /// The year a `with` settles on: the year it changes to, or else the year its era names.
    fn resolve_changed_year(
        &mut self,
        p: &ResidualProgram,
        calendar: CalendarId,
        year: i32,
        changed_year: Option<i32>,
        era: Option<&str>,
        era_year: Option<i32>,
    ) -> Result<i32, JsError> {
        if let Some(changed) = changed_year {
            return Ok(changed);
        }
        if era.is_some() != era_year.is_some() {
            return Err(self.type_error(p, "era and eraYear must be provided together".into()));
        }
        if era.is_some() {
            return self.resolve_calendar_year(p, calendar, None, era, era_year);
        }
        Ok(year)
    }

    /// The monthCode a `with` settles on, which the year moving stands in for when no month is
    /// given.
    fn settled_month_code(
        &mut self,
        p: &ResidualProgram,
        (changed_code, month_code): (Option<String>, String),
        (month_changed, year_moved): (bool, bool),
        (year, calendar, overflow): (i32, CalendarId, Overflow),
    ) -> Result<Option<i32>, JsError> {
        changed_code
            .or_else(|| (!month_changed && year_moved).then_some(month_code))
            .map(|code| self.allocate_string(code.into()))
            .map(|code| self.plain_date_month_code(p, code, calendar, year, overflow))
            .transpose()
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

    fn temporal_plain_year_month_change_fields(
        &mut self,
        p: &ResidualProgram,
        changes: Value,
        calendar: CalendarId,
    ) -> Result<
        (
            Option<i32>,
            Option<i32>,
            Option<String>,
            Option<String>,
            Option<i32>,
        ),
        JsError,
    > {
        self.validate_temporal_with_fields(p, changes)?;
        let (era, era_year) = self.read_calendar_era_fields(p, changes, calendar)?;
        let month_atom = self.intern_atom("month");
        let month_value = self.get_property(p, changes, month_atom)?;
        let month = self.plain_date_optional_integer(p, month_value)?;
        let month_code_atom = self.intern_atom("monthCode");
        let month_code = self.get_property(p, changes, month_code_atom)?;
        let month_code = if month_code.is_undefined() {
            None
        } else {
            Some(self.to_string(p, month_code)?)
        };
        let year_atom = self.intern_atom("year");
        let year_value = self.get_property(p, changes, year_atom)?;
        let year = self.plain_date_optional_integer(p, year_value)?;
        Ok((year, month, month_code, era, era_year))
    }
}
