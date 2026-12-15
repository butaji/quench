use super::*;
use quench_temporal::Overflow;

#[quench_macros::ext(TemporalDateFieldsVm)]
impl Vm {
    pub(super) fn plain_date_from_bag(
        &mut self,
        p: &ResidualProgram,
        value: Value,
        options: Value,
    ) -> Result<(IsoDate, String), JsError> {
        let calendar = self.read_bag_calendar(p, value)?;
        let day = self.plain_date_property(p, value, "day")?;
        let day = self.plain_date_optional_integer(p, day)?;
        let (era, era_year) = self.read_calendar_era_fields(p, value, &calendar)?;
        let month = self.plain_date_property(p, value, "month")?;
        let month = self.plain_date_optional_integer(p, month)?;
        let month_code_value = self.plain_date_property(p, value, "monthCode")?;
        let month_code = self.plain_date_time_month_code_from_value(p, month_code_value)?;
        let year = self.plain_date_property(p, value, "year")?;
        let year = self.plain_date_optional_integer(p, year)?;
        let overflow = self.plain_date_overflow(p, options)?;
        let Some(day) = day else {
            return Err(self.type_error(p, "Missing PlainDate field".into()));
        };
        let year = self.resolve_calendar_year(p, &calendar, year, era.as_deref(), era_year)?;
        let month_code = month_code
            .map(|month| self.calendarized_month_code(p, month, &calendar, year, overflow))
            .transpose()?;
        let month = self
            .agreed_month(p, month, month_code)?
            .ok_or_else(|| self.type_error(p, "Missing PlainDate field".into()))?;
        let date =
            self.plain_date_from_calendar_fields(p, year, month, day, &calendar, overflow)?;
        Ok((date, calendar))
    }

    /// Reads the `calendar` property of a date bag as a supported calendar identifier.
    fn read_bag_calendar(&mut self, p: &ResidualProgram, bag: Value) -> Result<String, JsError> {
        let calendar = self.plain_date_property(p, bag, "calendar")?;
        let calendar = match self.heap_reads().get(calendar) {
            None if calendar.is_undefined() => "iso8601".to_owned(),
            _ if let Some(value) = self.heap_reads().string(calendar) => {
                let value = value.host_string();
                temporal_date_parse::calendar_identifier_from_string(value)
                    .ok_or_else(|| self.range_error(p, "Invalid calendar".into()))?
            }
            Some(Cell::TemporalPlainDate { calendar, .. })
            | Some(Cell::TemporalPlainDateTime { calendar, .. })
            | Some(Cell::TemporalPlainMonthDay { calendar, .. })
            | Some(Cell::TemporalPlainYearMonth { calendar, .. }) => calendar.to_string(),
            Some(Cell::TemporalZonedDateTime { calendar, .. }) => calendar.to_string(),
            _ => return Err(self.type_error(p, "Invalid calendar".into())),
        };
        if !quench_intl::valid_calendar(&calendar) {
            return Err(self.range_error(p, "Invalid calendar".into()));
        }
        Ok(calendar)
    }

    pub(super) fn plain_date_month_code(
        &mut self,
        p: &ResidualProgram,
        value: Value,
        calendar: &str,
        year: i32,
        overflow: Overflow,
    ) -> Result<i32, JsError> {
        let code = self.temporal_month_code_to_string(p, value)?;
        self.parse_plain_date_month_code(p, &code, calendar, year, overflow)
    }

    pub(crate) fn temporal_month_code_to_string(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<String, JsError> {
        self.to_string(p, value)
    }

    pub(crate) fn parse_plain_date_month_code(
        &mut self,
        p: &ResidualProgram,
        code: &str,
        calendar: &str,
        year: i32,
        overflow: Overflow,
    ) -> Result<i32, JsError> {
        let parsed = parse_iso_month_code_syntax(code)
            .ok_or_else(|| self.range_error(p, "Invalid monthCode".into()))?;
        if matches!(calendar, "iso8601" | "gregory") {
            return parse_iso_month_code(code)
                .ok_or_else(|| self.range_error(p, "Invalid monthCode".into()));
        }
        let canonical_code = canonical_month_code(parsed);
        quench_intl::calendar_month_from_code(year, &canonical_code, calendar)
            .or_else(|| constrained_leap_month(year, &canonical_code, calendar, overflow))
            .or_else(|| {
                constrained_chinese_leap_month(parsed, &canonical_code, calendar, overflow)
            })
            .or_else(|| ordinary_month(parsed, &canonical_code))
            .map(|month| month as i32)
            .ok_or_else(|| self.range_error(p, "Invalid monthCode".into()))
    }

    pub(crate) fn calendarized_month_code(
        &mut self,
        p: &ResidualProgram,
        code: i32,
        calendar: &str,
        year: i32,
        overflow: Overflow,
    ) -> Result<i32, JsError> {
        let code = canonical_month_code(code);
        self.parse_plain_date_month_code(p, &code, calendar, year, overflow)
    }

    pub(crate) fn read_calendar_era_fields(
        &mut self,
        p: &ResidualProgram,
        bag: Value,
        calendar: &str,
    ) -> Result<(Option<String>, Option<i32>), JsError> {
        if !quench_intl::calendar_uses_eras(calendar) {
            return Ok((None, None));
        }
        let era_value = self.plain_date_property(p, bag, "era")?;
        let era = if era_value.is_undefined() {
            None
        } else {
            Some(self.to_string(p, era_value)?)
        };
        let era_year_value = self.plain_date_property(p, bag, "eraYear")?;
        let era_year = self.plain_date_optional_integer(p, era_year_value)?;
        Ok((era, era_year))
    }

    pub(crate) fn resolve_calendar_year(
        &mut self,
        p: &ResidualProgram,
        calendar: &str,
        year: Option<i32>,
        era: Option<&str>,
        era_year: Option<i32>,
    ) -> Result<i32, JsError> {
        if !quench_intl::calendar_uses_eras(calendar) {
            return year.ok_or_else(|| self.type_error(p, "Missing year".into()));
        }
        let era_year = match (era, era_year) {
            (Some(era), Some(era_year)) => Some(
                quench_intl::calendar_year_from_era(era, era_year, calendar)
                    .ok_or_else(|| self.range_error(p, "Invalid era".into()))?,
            ),
            (Some(_), None) | (None, Some(_)) => {
                return Err(self.type_error(p, "era and eraYear must be provided together".into()));
            }
            (None, None) => None,
        };
        match (year, era_year) {
            (Some(year), Some(era_year)) if year != era_year => {
                Err(self.range_error(p, "Conflicting year and era fields".into()))
            }
            (Some(year), _) | (None, Some(year)) => Ok(year),
            (None, None) => Err(self.type_error(p, "Missing year".into())),
        }
    }

    /// Merges a `month` and a `monthCode` that describe the same month, failing when they disagree.
    pub(super) fn agreed_month(
        &mut self,
        p: &ResidualProgram,
        month: Option<i32>,
        month_code: Option<i32>,
    ) -> Result<Option<i32>, JsError> {
        match (month, month_code) {
            (Some(month), Some(month_code)) if month != month_code => {
                Err(self.range_error(p, "month and monthCode must agree".into()))
            }
            (Some(month), _) => Ok(Some(month)),
            (None, month_code) => Ok(month_code),
        }
    }

    /// Converts calendar fields to an ISO date, constraining or rejecting out-of-range fields.
    pub(super) fn plain_date_from_calendar_fields(
        &mut self,
        p: &ResidualProgram,
        year: i32,
        month: i32,
        day: i32,
        calendar: &str,
        overflow: Overflow,
    ) -> Result<IsoDate, JsError> {
        if month < 1 || day < 1 {
            return Err(self.range_error(p, "Invalid PlainDate".into()));
        }
        let iso = quench_intl::calendar_date_to_iso_with_overflow(
            year,
            month as u32,
            day as u32,
            calendar,
            overflow,
        )
        .ok_or_else(|| self.range_error(p, "Invalid PlainDate".into()))?;
        checked_iso_date(iso.0, iso.1 as i32, iso.2 as i32)
            .ok_or_else(|| self.range_error(p, "Invalid PlainDate".into()))
    }
}

/// The month code text for a month number, where leap months are offset by `ISO_LEAP_MONTH_CODE_OFFSET`.
fn canonical_month_code(code: i32) -> String {
    if code >= ISO_LEAP_MONTH_CODE_OFFSET {
        format!("M{:02}L", code - ISO_LEAP_MONTH_CODE_OFFSET)
    } else {
        format!("M{code:02}")
    }
}

/// A constrained leap month falls back to the ordinary month it is attached to.
fn constrained_leap_month(
    year: i32,
    canonical_code: &str,
    calendar: &str,
    overflow: Overflow,
) -> Option<u32> {
    if overflow == Overflow::Reject || !canonical_code.ends_with('L') {
        return None;
    }
    let ordinary_code = match calendar {
        "hebrew" if canonical_code == "M05L" => HEBREW_LEAP_MONTH_FALLBACK,
        "chinese" | "dangi" => canonical_code.trim_end_matches('L'),
        _ => return None,
    };
    quench_intl::calendar_month_from_code(year, ordinary_code, calendar)
}

/// The month number of a constrained Chinese or Dangi leap month code.
fn constrained_chinese_leap_month(
    parsed: i32,
    canonical_code: &str,
    calendar: &str,
    overflow: Overflow,
) -> Option<u32> {
    (overflow == Overflow::Constrain &&  matches!(calendar, "chinese" | "dangi")
        && canonical_code.ends_with('L')
        && parsed <= ISO_MONTHS_PER_YEAR)
        .then(|| {
            canonical_code
                .strip_prefix('M')?
                .strip_suffix('L')?
                .parse::<u32>()
                .ok()
        })
        .flatten()
}

/// The month number of an ordinary (non-leap) month code.
fn ordinary_month(parsed: i32, canonical_code: &str) -> Option<u32> {
    (!canonical_code.ends_with('L') && parsed <= ISO_MONTHS_PER_YEAR).then_some(parsed as u32)
}
