use super::*;
use quench_temporal::Overflow;

/// How a property bag names its month, once its fields are read.
enum MonthDaySource {
    MonthCode(String),
    Ordinal(i32),
    BareMonthCode(String),
    Iso,
}

/// The fields of a PlainMonthDay property bag, read in the order the spec reads them.
struct MonthDayBag {
    calendar: CalendarId,
    day: i32,
    month: Option<i32>,
    month_code_text: Option<String>,
    month_code: Option<i32>,
    year: i32,
    year_supplied: bool,
}

/// The monthCode whose length a month-code bag reads, with that length: the code itself, or, for a
/// constrained leap-month code the calendar has no length for, its regular month.
fn month_code_days<'a>(
    fields: &MonthDayBag,
    code: &'a str,
    overflow: Overflow,
) -> Option<(&'a str, u32)> {
    let calendar = fields.calendar;
    match quench_intl::calendar_days_in_month_for_code(fields.year, code, calendar) {
        Some(days) => Some((code, days)),
        None => {
            let regular = code
                .strip_suffix('L')
                .filter(|_| overflow == Overflow::Constrain)?;
            let days =
                quench_intl::calendar_days_in_month_for_code(fields.year, regular, calendar)?;
            Some((regular, days))
        }
    }
}

#[quench_macros::ext(TemporalPlainMonthDayBagVm)]
impl Vm {
    fn temporal_plain_month_day_from_bag(
        &mut self,
        p: &ResidualProgram,
        constructor: Value,
        bag: Value,
        options: Value,
    ) -> Result<Value, JsError> {
        let mut fields = self.read_month_day_bag(p, bag)?;
        let overflow = self.plain_date_overflow(p, options)?;
        match self.month_day_source(p, &mut fields)? {
            MonthDaySource::MonthCode(code) => {
                self.month_day_from_month_code_bag(p, constructor, fields, &code, overflow)
            }
            MonthDaySource::Ordinal(month) => {
                self.month_day_from_ordinal_bag(p, constructor, fields, month, overflow)
            }
            MonthDaySource::BareMonthCode(code) => {
                self.month_day_from_bare_month_code(p, constructor, fields, &code, overflow)
            }
            MonthDaySource::Iso => self.month_day_from_iso_fields(p, constructor, fields, overflow),
        }
    }

    /// Chooses how a property bag names its month, after the checks that come before the choice.
    fn month_day_source(
        &mut self,
        p: &ResidualProgram,
        fields: &mut MonthDayBag,
    ) -> Result<MonthDaySource, JsError> {
        let non_iso_calendar =
            !matches!(fields.calendar, CalendarId::Iso8601 | CalendarId::Gregory);
        if fields.calendar != CalendarId::Iso8601 && !fields.year_supplied && fields.month.is_some()
        {
            return Err(self.type_error(p, "Missing year".into()));
        }
        let year_named = non_iso_calendar && fields.year_supplied;
        let month_code_only = fields.month.is_none() && !fields.year_supplied && non_iso_calendar;
        Ok(match (fields.month_code_text.take(), fields.month) {
            (Some(code), _) if year_named => MonthDaySource::MonthCode(code),
            (None, Some(month)) if year_named => MonthDaySource::Ordinal(month),
            (Some(code), _) if month_code_only => MonthDaySource::BareMonthCode(code),
            _ => MonthDaySource::Iso,
        })
    }

    /// Reads the fields of a PlainMonthDay property bag in the order the spec reads them.
    fn read_month_day_bag(
        &mut self,
        p: &ResidualProgram,
        bag: Value,
    ) -> Result<MonthDayBag, JsError> {
        let calendar_atom = self.intern_atom("calendar");
        let calendar_value = self.get_property(p, bag, calendar_atom)?;
        let calendar = self.temporal_calendar_property(p, calendar_value)?;
        let day_atom = self.intern_atom("day");
        let day = self.get_property(p, bag, day_atom)?;
        if day.is_undefined() {
            return Err(self.type_error(p, "Missing day".into()));
        }
        let day = self.plain_date_positive_integer(p, day)?;
        let (era, era_year) = self.read_calendar_era_fields(p, bag, calendar)?;
        let month_atom = self.intern_atom("month");
        let month_value = self.get_property(p, bag, month_atom)?;
        let month = self.plain_date_optional_integer(p, month_value)?;
        let month_code_text = self.read_bag_month_code_text(p, bag)?;
        let month_code = self.parse_bag_month_code(p, month_code_text.as_deref())?;
        let year_atom = self.intern_atom("year");
        let year_value = self.get_property(p, bag, year_atom)?;
        let supplied_year = self.plain_date_optional_integer(p, year_value)?;
        let year = self.month_day_bag_year(p, calendar, supplied_year, era, era_year)?;
        Ok(MonthDayBag {
            calendar,
            day,
            month,
            month_code_text,
            month_code,
            year,
            year_supplied: !year_value.is_undefined(),
        })
    }

    /// The text of a bag's `monthCode` property, when the bag supplies one.
    fn read_bag_month_code_text(
        &mut self,
        p: &ResidualProgram,
        bag: Value,
    ) -> Result<Option<String>, JsError> {
        let month_code_atom = self.intern_atom("monthCode");
        let month_code = self.get_property(p, bag, month_code_atom)?;
        if month_code.is_undefined() {
            Ok(None)
        } else {
            Ok(Some(self.to_string(p, month_code)?))
        }
    }

    /// The ISO month code that a bag's monthCode text names, where it names one.
    fn parse_bag_month_code(
        &mut self,
        p: &ResidualProgram,
        text: Option<&str>,
    ) -> Result<Option<i32>, JsError> {
        text.map(|text| {
            crate::temporal_date::parse_iso_month_code_syntax(text)
                .ok_or_else(|| self.range_error(p, "Invalid monthCode".into()))
        })
        .transpose()
    }

    /// The reference year of a property bag: its resolved year, or the default when it names none.
    fn month_day_bag_year(
        &mut self,
        p: &ResidualProgram,
        calendar: CalendarId,
        supplied_year: Option<i32>,
        era: Option<String>,
        era_year: Option<i32>,
    ) -> Result<i32, JsError> {
        let calendar_uses_eras = quench_intl::calendar_uses_eras(calendar);
        let has_relevant_year_fields =
            supplied_year.is_some() || calendar_uses_eras && (era.is_some() || era_year.is_some());
        let year = if has_relevant_year_fields {
            self.resolve_calendar_year(p, calendar, supplied_year, era.as_deref(), era_year)?
        } else {
            DEFAULT_REFERENCE_ISO_YEAR
        };
        if calendar != CalendarId::Iso8601
            && !(crate::temporal_date::MIN_ISO_YEAR..=crate::temporal_date::MAX_ISO_YEAR)
                .contains(&year)
        {
            return Err(self.range_error(p, "Invalid PlainMonthDay".into()));
        }
        Ok(year)
    }

    /// A non-ISO bag that names its month by a monthCode the calendar may carry as a leap month.
    fn month_day_from_bare_month_code(
        &mut self,
        p: &ResidualProgram,
        constructor: Value,
        fields: MonthDayBag,
        code: &str,
        overflow: Overflow,
    ) -> Result<Value, JsError> {
        let iso = quench_intl::calendar_reference_date_from_code(
            code,
            fields.day as u32,
            fields.calendar,
            overflow,
        )
        .ok_or_else(|| self.range_error(p, "Invalid PlainMonthDay".into()))?;
        self.make_plain_month_day(p, constructor, iso.1, iso.2, fields.calendar, iso.0)
    }

    /// A non-ISO bag that names its month by monthCode, with the year it is read in.
    fn month_day_from_month_code_bag(
        &mut self,
        p: &ResidualProgram,
        constructor: Value,
        fields: MonthDayBag,
        code: &str,
        overflow: Overflow,
    ) -> Result<Value, JsError> {
        let ordinal = self.month_code_ordinal(p, &fields, code, overflow)?;
        if fields.month.is_some_and(|month| month != ordinal as i32) {
            return Err(self.range_error(p, "month and monthCode must agree".into()));
        }
        let (reference_code, days_in_month) = month_code_days(&fields, code, overflow)
            .ok_or_else(|| self.range_error(p, "Invalid PlainMonthDay".into()))?;
        if fields.day < 1 || (overflow == Overflow::Reject && fields.day as u32 > days_in_month) {
            return Err(self.range_error(p, "Invalid PlainMonthDay".into()));
        }
        let day = (fields.day as u32).min(days_in_month);
        let (reference_year, reference_month, reference_day) =
            quench_intl::calendar_reference_date_from_code(
                reference_code,
                day,
                fields.calendar,
                overflow,
            )
            .ok_or_else(|| self.range_error(p, "Invalid PlainMonthDay".into()))?;
        self.make_plain_month_day(
            p,
            constructor,
            reference_month,
            reference_day,
            fields.calendar,
            reference_year,
        )
    }

    /// The ordinal a monthCode names in the bag's calendar, where a constrained leap-month code
    /// may name its regular month instead.
    fn month_code_ordinal(
        &mut self,
        p: &ResidualProgram,
        fields: &MonthDayBag,
        code: &str,
        overflow: Overflow,
    ) -> Result<u32, JsError> {
        let calendar = fields.calendar;
        quench_intl::calendar_month_from_code(fields.year, code, calendar)
            .or_else(|| {
                (overflow == Overflow::Constrain && code.ends_with('L'))
                    .then(|| &code[..code.len() - 1])
                    .and_then(|code| {
                        quench_intl::calendar_month_from_code(fields.year, code, calendar)
                    })
            })
            .or_else(|| {
                (overflow == Overflow::Constrain
                    && matches!(calendar, CalendarId::Chinese | CalendarId::Dangi)
                    && code.ends_with('L'))
                .then(|| {
                    code.strip_prefix('M')?
                        .strip_suffix('L')?
                        .parse::<u32>()
                        .ok()
                })
                .flatten()
            })
            .ok_or_else(|| self.range_error(p, "Invalid monthCode".into()))
    }

    /// A non-ISO bag that names its month by ordinal.
    fn month_day_from_ordinal_bag(
        &mut self,
        p: &ResidualProgram,
        constructor: Value,
        fields: MonthDayBag,
        requested_month: i32,
        overflow: Overflow,
    ) -> Result<Value, JsError> {
        let code = self.ordinal_month_code(p, &fields, requested_month, overflow)?;
        let maximum_day =
            quench_intl::calendar_days_in_month_for_code(fields.year, &code, fields.calendar)
                .ok_or_else(|| self.range_error(p, "Invalid PlainMonthDay".into()))?;
        if fields.day < 1 || (overflow == Overflow::Reject && fields.day as u32 > maximum_day) {
            return Err(self.range_error(p, "Invalid PlainMonthDay".into()));
        }
        let day = (fields.day as u32).min(maximum_day);
        let reference =
            quench_intl::calendar_reference_date_from_code(&code, day, fields.calendar, overflow)
                .ok_or_else(|| self.range_error(p, "Invalid PlainMonthDay".into()))?;
        self.make_plain_month_day(
            p,
            constructor,
            reference.1,
            reference.2,
            fields.calendar,
            reference.0,
        )
    }

    /// The monthCode of the requested ordinal month; a constrained request steps back to the
    /// nearest month the calendar has in that year.
    fn ordinal_month_code(
        &mut self,
        p: &ResidualProgram,
        fields: &MonthDayBag,
        requested_month: i32,
        overflow: Overflow,
    ) -> Result<String, JsError> {
        let ordinal = if overflow == Overflow::Constrain {
            requested_month.clamp(1, quench_intl::MAX_CALENDAR_MONTHS_PER_YEAR as i32)
        } else {
            requested_month
        };
        let mut resolved_ordinal = u32::try_from(ordinal).ok();
        loop {
            let Some(candidate) = resolved_ordinal else {
                return Err(self.range_error(p, "Invalid PlainMonthDay".into()));
            };
            if let Some(code) = quench_intl::calendar_month_code_for_ordinal(
                fields.year,
                candidate,
                fields.calendar,
            ) {
                return Ok(code);
            }
            if overflow == Overflow::Reject || candidate <= 1 {
                return Err(self.range_error(p, "Invalid PlainMonthDay".into()));
            }
            resolved_ordinal = Some(candidate - 1);
        }
    }

    /// A bag resolved against the ISO calendar's month and month code.
    fn month_day_from_iso_fields(
        &mut self,
        p: &ResidualProgram,
        constructor: Value,
        fields: MonthDayBag,
        overflow: Overflow,
    ) -> Result<Value, JsError> {
        let month = self.iso_month_of_bag(p, &fields)?;
        if month < 1 || fields.day < 1 {
            return Err(self.range_error(p, "Invalid PlainMonthDay".into()));
        }
        let month = if overflow == Overflow::Constrain {
            month.clamp(1, crate::temporal_date::ISO_MONTHS_PER_YEAR)
        } else {
            month
        };
        let max_day = iso_days_in_month(fields.year, month).unwrap_or(LONGEST_ISO_MONTH_DAYS);
        let day = if overflow == Overflow::Constrain {
            fields.day.min(max_day)
        } else {
            fields.day
        };
        if day > max_day {
            return Err(self.range_error(p, "Invalid PlainMonthDay".into()));
        }
        self.make_plain_month_day(
            p,
            constructor,
            month as u32,
            day as u32,
            fields.calendar,
            DEFAULT_REFERENCE_ISO_YEAR,
        )
    }

    /// The ISO month of a bag, from its month and monthCode, which must agree when both are given.
    fn iso_month_of_bag(
        &mut self,
        p: &ResidualProgram,
        fields: &MonthDayBag,
    ) -> Result<i32, JsError> {
        let month_code = fields
            .month_code
            .map(|month| {
                (1..=crate::temporal_date::ISO_MONTHS_PER_YEAR)
                    .contains(&month)
                    .then_some(month)
                    .ok_or_else(|| self.range_error(p, "Invalid monthCode".into()))
            })
            .transpose()?;
        self.temporal_month(p, fields.month, month_code)
    }
}
