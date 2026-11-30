use super::*;

/// The date a `with` call starts from, in the receiver's calendar.
struct WithBase {
    year: i32,
    month: i32,
    day: i32,
}

/// The calendar fields a `with` bag supplies, in the order they are read.
struct WithChanges {
    day: Option<i32>,
    era: Option<String>,
    era_year: Option<i32>,
    month: Option<i32>,
    month_code: Option<String>,
    year: Option<i32>,
}

/// The date fields a `with` call starts from: the calendar's fields when it has them, else the ISO ones.
fn with_base(
    iso_year: i32,
    iso_month: u32,
    iso_day: u32,
    calendar_fields: &Option<quench_intl::CalendarDate>,
) -> WithBase {
    WithBase {
        year: calendar_fields
            .as_ref()
            .map_or(iso_year, |fields| fields.year),
        month: calendar_fields
            .as_ref()
            .map_or(iso_month as i32, |fields| fields.month as i32),
        day: calendar_fields
            .as_ref()
            .map_or(iso_day as i32, |fields| fields.day as i32),
    }
}

#[quench_macros::ext(TemporalDateWithVm)]
impl Vm {
    pub(super) fn temporal_plain_date_with(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let (iso_year, iso_month, iso_day, calendar) = self.temporal_plain_date_slots(p, this)?;
        let calendar_fields =
            quench_intl::calendar_fields_from_iso(iso_year, iso_month, iso_day, &calendar);
        let base = with_base(iso_year, iso_month, iso_day, &calendar_fields);
        let changes = args.first().copied().unwrap_or(Value::UNDEFINED);
        self.validate_with_changes(p, changes)?;
        let changes = self.read_with_changes(p, changes, &calendar)?;
        let year = self.with_year(p, &changes, &calendar, base.year)?;
        let mut month_code = changes.month_code;
        if changes.month.is_none() && month_code.is_none() && year != base.year {
            month_code = calendar_fields.map(|fields| fields.month_code);
        }
        let options = args.get(1).copied().unwrap_or(Value::UNDEFINED);
        let primitive_options = !options.is_undefined() && !self.is_object_like(options);
        let constrain = self.read_with_overflow(p, options, primitive_options)?;
        let month_code = self.with_month_code(p, month_code, &calendar, year, constrain)?;
        let month = self
            .agreed_month(p, changes.month, month_code)?
            .unwrap_or(base.month);
        let day = changes.day.unwrap_or(base.day);
        let date =
            self.plain_date_from_calendar_fields(p, year, month, day, &calendar, constrain)?;
        if primitive_options {
            return Err(self.type_error(p, "Invalid options".into()));
        }
        Ok(self.allocate_plain_date(date, calendar))
    }

    /// The month code a `with` call names, parsed in the target calendar.
    fn with_month_code(
        &mut self,
        p: &ResidualProgram,
        month_code: Option<String>,
        calendar: &str,
        year: i32,
        constrain: bool,
    ) -> Result<Option<i32>, JsError> {
        match month_code {
            Some(text) => {
                let value = self.allocate_string(text.into());
                Ok(Some(self.plain_date_month_code(
                    p, value, calendar, year, constrain,
                )?))
            }
            None => Ok(None),
        }
    }

    /// Rejects a `with` bag that is not a plain object, or that carries a calendar or time zone.
    fn validate_with_changes(
        &mut self,
        p: &ResidualProgram,
        changes: Value,
    ) -> Result<(), JsError> {
        if !self.is_object_like(changes)
            || self.heap_reads().array(changes).is_some()
            || matches!(
                self.heap_reads().get(changes),
                Some(
                    Cell::TemporalPlainDate { .. }
                        | Cell::TemporalPlainDateTime { .. }
                        | Cell::TemporalPlainMonthDay { .. }
                        | Cell::TemporalPlainYearMonth { .. }
                        | Cell::TemporalZonedDateTime { .. }
                )
            )
        {
            return Err(self.type_error(p, "Invalid fields".into()));
        }
        for name in ["calendar", "timeZone"] {
            if !self.plain_date_property(p, changes, name)?.is_undefined() {
                return Err(self.type_error(p, "Invalid fields".into()));
            }
        }
        Ok(())
    }

    /// Reads the calendar fields of a `with` bag, failing when it supplies none of them.
    fn read_with_changes(
        &mut self,
        p: &ResidualProgram,
        changes: Value,
        calendar: &str,
    ) -> Result<WithChanges, JsError> {
        let day = self.plain_date_property(p, changes, "day")?;
        let day = self.plain_date_optional_integer(p, day)?;
        let (era, era_year) = self.read_calendar_era_fields(p, changes, calendar)?;
        let month = self.plain_date_property(p, changes, "month")?;
        let month = self.plain_date_optional_integer(p, month)?;
        let month_code = self.plain_date_property(p, changes, "monthCode")?;
        let month_code = if month_code.is_undefined() {
            None
        } else {
            Some(self.to_string(p, month_code)?)
        };
        let year = self.plain_date_property(p, changes, "year")?;
        let year = self.plain_date_optional_integer(p, year)?;
        let supplies_nothing = day.is_none()
            && month.is_none()
            && month_code.is_none()
            && year.is_none()
            && era.is_none()
            && era_year.is_none();
        if supplies_nothing {
            return Err(self.type_error(p, "Invalid fields".into()));
        }
        Ok(WithChanges {
            day,
            era,
            era_year,
            month,
            month_code,
            year,
        })
    }

    /// The year a `with` call ends with: the supplied year, else the base year, else the era year.
    fn with_year(
        &mut self,
        p: &ResidualProgram,
        changes: &WithChanges,
        calendar: &str,
        base_year: i32,
    ) -> Result<i32, JsError> {
        match changes.year {
            Some(year) => Ok(year),
            None if changes.era.is_none() && changes.era_year.is_none() => Ok(base_year),
            None => self.resolve_calendar_year(
                p,
                calendar,
                None,
                changes.era.as_deref(),
                changes.era_year,
            ),
        }
    }

    /// Reads the overflow option and returns whether the date is constrained.
    fn read_with_overflow(
        &mut self,
        p: &ResidualProgram,
        options: Value,
        primitive_options: bool,
    ) -> Result<bool, JsError> {
        let overflow_value = if options.is_undefined() || primitive_options {
            Value::UNDEFINED
        } else {
            self.plain_date_property(p, options, "overflow")?
        };
        let overflow = if overflow_value.is_undefined() {
            "constrain".to_owned()
        } else {
            self.to_string(p, overflow_value)?
        };
        if !matches!(overflow.as_str(), "constrain" | "reject") {
            return Err(self.range_error(p, "Invalid overflow".into()));
        }
        Ok(overflow == "constrain")
    }
}
