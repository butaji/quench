use crate::intl_prelude::*;
use crate::temporal_date_projection::TemporalDateProjectionVm;

pub(crate) mod fields;
pub(crate) mod from;
pub(crate) mod getters;
pub(crate) mod install;
pub(crate) mod native;
pub(crate) mod with;

pub(super) const ISO_MONTHS_PER_YEAR: i32 = 12;
const HEBREW_LEAP_MONTH_FALLBACK: &str = "M06";
pub(super) use quench_runtime::units::ISO_DAYS_PER_WEEK;
const ISO_WEEK_NUMBER_ADJUSTMENT: i64 = 10;
const ISO_UNIX_EPOCH_WEEKDAY: i64 = 4;
const ISO_COMMON_WEEKS_PER_YEAR: i64 = 52;
const ISO_LONG_WEEKS_PER_YEAR: i64 = 53;
const ISO_THURSDAY: i64 = 4;
const ISO_WEDNESDAY: i64 = 3;
const ISO_JANUARY: u32 = 1;
const ISO_FEBRUARY: i32 = 2;
const ISO_JANUARY_FIRST: u32 = 1;
pub(super) const MIN_ISO_YEAR: i32 = -271_821;
pub(super) const MAX_ISO_YEAR: i32 = 275_760;
pub(crate) const MAX_BASIC_ISO_YEAR: i32 = 9_999;
const BASIC_ISO_YEAR_DIGITS: usize = 4;
const EXTENDED_ISO_YEAR_DIGITS: usize = 6;
const ISO_MONTH_DAY_DIGITS: usize = 2;
pub(super) const ISO_MONTH_CODE_DIGITS: usize = 2;
const MONTHS_BEFORE_ISO_YEAR: i32 = 1;
const ISO_FEBRUARY_LEAP_DAYS: i32 = 29;
pub(crate) const LONGEST_ISO_MONTH_DAYS: i32 = 31;
const MIN_ISO_DATE_MONTH: u32 = 4;
const MIN_ISO_DATE_DAY: u32 = 19;
const MAX_ISO_DATE_MONTH: u32 = 9;
const MAX_ISO_DATE_DAY: u32 = 13;
/// The year, month and day: the leading arguments of the PlainDate and PlainDateTime constructors.
const ISO_DATE_ARGUMENTS: usize = 3;
const PLAIN_DATE_CALENDAR_ARGUMENT_INDEX: usize = 3;

pub(super) fn parse_iso_month_code(code: &str) -> Option<i32> {
    parse_iso_month_code_syntax(code).filter(|month| (1..=ISO_MONTHS_PER_YEAR).contains(month))
}

pub(super) fn parse_iso_month_code_syntax(code: &str) -> Option<i32> {
    let month_code = code.strip_prefix('M')?;
    let (digits, leap) = if let Some(digits) = month_code.strip_suffix('L') {
        (digits, true)
    } else {
        (month_code, false)
    };
    if digits.len() != ISO_MONTH_CODE_DIGITS || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let month = digits.parse::<i32>().ok()?;
    Some(if leap {
        month + ISO_LEAP_MONTH_CODE_OFFSET
    } else {
        month
    })
}

const ISO_LEAP_MONTH_CODE_OFFSET: i32 = 1_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct IsoDate {
    pub(super) year: i32,
    pub(super) month: u32,
    pub(super) day: u32,
}

#[quench_macros::ext(TemporalDateVm)]
impl Vm {
    pub(super) fn temporal_plain_date_construct(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
        new_target: Value,
    ) -> Result<Value, JsError> {
        let date = self.construct_iso_date(p, args)?;
        let calendar = match args
            .get(PLAIN_DATE_CALENDAR_ARGUMENT_INDEX)
            .copied()
            .unwrap_or(Value::UNDEFINED)
        {
            value if value.is_undefined() => "iso8601".to_owned(),
            value if self.heap_reads().is_string(value) => self.to_string(p, value)?,
            _ => return Err(self.type_error(p, "Invalid calendar".into())),
        };
        let calendar = quench_intl::calendar_alias(&calendar);
        if !quench_intl::valid_calendar(&calendar) {
            return Err(self.range_error(p, "Invalid calendar".into()));
        }
        let date = date.ok_or_else(|| self.range_error(p, "Invalid PlainDate".into()))?;
        self.make_temporal_plain_date(p, date, calendar, new_target)
    }

    /// The ISO date a PlainDate or PlainDateTime constructor's leading year, month and day arguments name,
    /// each converted in order; `None` where they name no valid ISO date, which the constructor raises after
    /// converting its other arguments.
    pub(super) fn construct_iso_date(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Option<IsoDate>, JsError> {
        let mut fields = [0; ISO_DATE_ARGUMENTS];
        for (index, field) in fields.iter_mut().enumerate() {
            *field = self.plain_date_integer(p, args.get(index).copied().unwrap_or(Value::UNDEFINED))?;
        }
        let [year, month, day] = fields;
        Ok(checked_iso_date(year, month, day))
    }

    pub(super) fn plain_date_integer(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<i32, JsError> {
        let number = self.to_number(p, value)?;
        if !number.is_finite()
            || number.trunc() < f64::from(i32::MIN)
            || number.trunc() > f64::from(i32::MAX)
        {
            return Err(self.range_error(p, "Invalid PlainDate".into()));
        }
        Ok(number.trunc() as i32)
    }

    pub(super) fn plain_date_positive_integer(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<i32, JsError> {
        let integer = self.plain_date_integer(p, value)?;
        if integer <= 0 {
            return Err(self.range_error(p, "Date field must be positive".into()));
        }
        Ok(integer)
    }

    pub(super) fn make_temporal_plain_date(
        &mut self,
        p: &ResidualProgram,
        date: IsoDate,
        calendar: String,
        new_target: Value,
    ) -> Result<Value, JsError> {
        let prototype = self.constructor_prototype(p, new_target, self.proto.object)?;
        Ok(self.allocate_cell(Cell::TemporalPlainDate {
            object: Box::new(Self::empty_object(prototype)),
            year: date.year,
            month: date.month,
            day: date.day,
            calendar: Box::new(calendar),
        }))
    }

    pub(super) fn temporal_plain_date_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::TemporalPlainDateWith => self.temporal_plain_date_with(p, this, args),
            Native::TemporalPlainDateWithCalendar => {
                self.temporal_plain_date_with_calendar(p, this, args)
            }
            Native::TemporalPlainDateFrom => {
                let constructor = self.temporal_plain_date_constructor(p)?;
                self.temporal_plain_date_from(p, constructor, args)
            }
            Native::TemporalPlainDateCompare => self.temporal_plain_date_compare(p, args),
            Native::TemporalPlainDateEquals => self.temporal_plain_date_equals(p, this, args),
            _ => self.temporal_plain_date_native_other(p, native, this, args),
        }
    }

    fn temporal_plain_date_with_calendar(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let (year, month, day, _) = self.temporal_plain_date_slots(p, this)?;
        let calendar = args.first().copied().unwrap_or(Value::UNDEFINED);
        let calendar = match self.heap_reads().get(calendar) {
            _ if let Some(value) = self.heap_reads().string(calendar) => {
                let text = value.host_string();
                temporal_date_parse::calendar_identifier_from_string(text)
                    .ok_or_else(|| self.range_error(p, "Invalid calendar".into()))?
            }
            Some(Cell::TemporalPlainDate { calendar, .. })
            | Some(Cell::TemporalPlainDateTime { calendar, .. })
            | Some(Cell::TemporalPlainMonthDay { calendar, .. })
            | Some(Cell::TemporalPlainYearMonth { calendar, .. }) => calendar.to_string(),
            Some(Cell::TemporalZonedDateTime { calendar, .. }) => calendar.to_string(),
            _ => return Err(self.type_error(p, "Invalid calendar".into())),
        };
        let date = checked_iso_date(year, month as i32, day as i32)
            .ok_or_else(|| self.range_error(p, "Invalid PlainDate".into()))?;
        Ok(self.allocate_plain_date(date, calendar))
    }

    pub(super) fn plain_date_overflow(
        &mut self,
        p: &ResidualProgram,
        options: Value,
    ) -> Result<bool, JsError> {
        if options.is_undefined() {
            return Ok(true);
        }
        if !self.is_object_like(options) {
            return Err(self.type_error(p, "Options must be an object".into()));
        }
        let atom = self.intern_atom("overflow");
        let value = self.get_property(p, options, atom)?;
        if value.is_undefined() {
            return Ok(true);
        }
        match self.to_string(p, value)?.as_str() {
            "constrain" => Ok(true),
            "reject" => Ok(false),
            _ => Err(self.range_error(p, "Invalid overflow option".into())),
        }
    }

    pub(super) fn temporal_plain_date_to_string(
        &mut self,
        p: &ResidualProgram,
        year: i32,
        month: u32,
        day: u32,
        calendar: &str,
        options: Value,
    ) -> Result<String, JsError> {
        let calendar_name = if options.is_undefined() {
            "auto".to_owned()
        } else {
            if !self.is_object_like(options) {
                return Err(self.type_error(p, "Options must be an object".into()));
            }
            let atom = self.intern_atom("calendarName");
            let value = self.get_property(p, options, atom)?;
            if value.is_undefined() {
                "auto".to_owned()
            } else {
                self.to_string(p, value)?
            }
        };
        if !matches!(
            calendar_name.as_str(),
            "auto" | "always" | "never" | "critical"
        ) {
            return Err(self.range_error(p, "Invalid calendarName".into()));
        }
        let date = format_iso_date(year, month, day);
        let include_calendar = calendar_name == "always"
            || calendar_name == "critical"
            || calendar_name == "auto" && calendar != "iso8601";
        if !include_calendar {
            return Ok(date);
        }
        let critical_marker = if calendar_name == "critical" { "!" } else { "" };
        Ok(format!("{date}[{critical_marker}u-ca={calendar}]"))
    }

    fn plain_date_property(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        name: &str,
    ) -> Result<Value, JsError> {
        let atom = self.intern_atom(name);
        self.get_property(p, object, atom)
    }

    fn allocate_plain_date(&mut self, date: IsoDate, calendar: String) -> Value {
        self.allocate_cell(Cell::TemporalPlainDate {
            object: Box::new(Self::empty_object(self.proto.temporal_plain_date)),
            year: date.year,
            month: date.month,
            day: date.day,
            calendar: Box::new(calendar),
        })
    }

    pub(super) fn plain_date_optional_integer(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<Option<i32>, JsError> {
        if value.is_undefined() {
            return Ok(None);
        }
        self.plain_date_integer(p, value).map(Some)
    }

    pub(super) fn temporal_plain_date_slots(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<(i32, u32, u32, String), JsError> {
        match self.heap_reads().get(value) {
            Some(Cell::TemporalPlainDate {
                year,
                month,
                day,
                calendar,
                ..
            }) => Ok((*year, *month, *day, calendar.to_string())),
            _ => Err(self.type_error(
                p,
                "Temporal.PlainDate method called on incompatible receiver".into(),
            )),
        }
    }
}

pub(super) fn iso_day_of_week(date: IsoDate) -> u32 {
    let weekday =
        (days_from_iso_date(date) + ISO_UNIX_EPOCH_WEEKDAY - 1).rem_euclid(ISO_DAYS_PER_WEEK) + 1;
    weekday as u32
}

pub(super) fn iso_day_of_year(date: IsoDate) -> u32 {
    (ISO_JANUARY..date.month)
        .filter_map(|month| iso_days_in_month(date.year, month as i32))
        .sum::<i32>() as u32
        + date.day
}

pub(super) fn iso_days_in_year(year: i32) -> u32 {
    (ISO_JANUARY..=ISO_MONTHS_PER_YEAR as u32)
        .filter_map(|month| iso_days_in_month(year, month as i32))
        .sum::<i32>() as u32
}

pub(super) fn iso_is_leap_year(year: i32) -> bool {
    iso_days_in_month(year, ISO_FEBRUARY) == Some(ISO_FEBRUARY_LEAP_DAYS)
}

fn iso_weeks_in_year(year: i32) -> i64 {
    let january_first = IsoDate {
        year,
        month: ISO_JANUARY,
        day: ISO_JANUARY_FIRST,
    };
    let weekday = i64::from(iso_day_of_week(january_first));
    if weekday == ISO_THURSDAY || (weekday == ISO_WEDNESDAY && iso_is_leap_year(year)) {
        ISO_LONG_WEEKS_PER_YEAR
    } else {
        ISO_COMMON_WEEKS_PER_YEAR
    }
}

pub(super) fn temporal_iso_week(date: IsoDate, calendar: &str) -> Option<(i32, i32)> {
    if calendar != "iso8601" {
        return None;
    }
    let week = (i64::from(iso_day_of_year(date)) - i64::from(iso_day_of_week(date))
        + ISO_WEEK_NUMBER_ADJUSTMENT)
        / ISO_DAYS_PER_WEEK;
    if week < 1 {
        Some((
            (week + iso_weeks_in_year(date.year - 1)) as i32,
            date.year - 1,
        ))
    } else if week > iso_weeks_in_year(date.year) {
        Some((1, date.year + 1))
    } else {
        Some((week as i32, date.year))
    }
}

pub(super) fn checked_iso_date(year: i32, month: i32, day: i32) -> Option<IsoDate> {
    if !(MIN_ISO_YEAR..=MAX_ISO_YEAR).contains(&year) {
        return None;
    }
    let month = u32::try_from(month).ok()?;
    let day = u32::try_from(day).ok()?;
    if !(1..=ISO_MONTHS_PER_YEAR as u32).contains(&month)
        || !(1..=iso_days_in_month(year, month as i32)? as u32).contains(&day)
    {
        return None;
    }
    let date = IsoDate { year, month, day };
    iso_date_in_range(date).then_some(date)
}

pub(super) fn iso_days_in_month(year: i32, month: i32) -> Option<i32> {
    quench_temporal::days_in_month(year, u32::try_from(month).ok()?).map(|days| days as i32)
}

pub(super) fn shift_iso_months(date: IsoDate, delta: i128) -> Option<IsoDate> {
    let month_index = i128::from(date.year) * i128::from(ISO_MONTHS_PER_YEAR)
        + i128::from(date.month - MONTHS_BEFORE_ISO_YEAR as u32)
        + delta;
    let year = i32::try_from(month_index.div_euclid(i128::from(ISO_MONTHS_PER_YEAR))).ok()?;
    let month = u32::try_from(month_index.rem_euclid(i128::from(ISO_MONTHS_PER_YEAR))).ok()? + 1;
    let day = date.day.min(iso_days_in_month(year, month as i32)? as u32);
    checked_iso_date(year, month as i32, day as i32)
}

pub(super) fn shift_iso_days(date: IsoDate, days: i64) -> Option<IsoDate> {
    let absolute_day = days_from_iso_date(date).checked_add(days)?;
    let shifted = iso_date_from_days(absolute_day)?;
    iso_date_in_range(shifted).then_some(shifted)
}

fn iso_date_in_range(date: IsoDate) -> bool {
    (date.year, date.month, date.day) >= (MIN_ISO_YEAR, MIN_ISO_DATE_MONTH, MIN_ISO_DATE_DAY)
        && (date.year, date.month, date.day) <= (MAX_ISO_YEAR, MAX_ISO_DATE_MONTH, MAX_ISO_DATE_DAY)
}

pub(super) fn days_from_iso_date(date: IsoDate) -> i64 {
    quench_temporal::days_from_civil(date.into())
}

fn iso_date_from_days(days: i64) -> Option<IsoDate> {
    quench_temporal::civil_from_days(days).map(Into::into)
}

impl From<IsoDate> for quench_temporal::IsoDate {
    fn from(date: IsoDate) -> Self {
        Self {
            year: date.year,
            month: date.month,
            day: date.day,
        }
    }
}

impl From<quench_temporal::IsoDate> for IsoDate {
    fn from(date: quench_temporal::IsoDate) -> Self {
        Self {
            year: date.year,
            month: date.month,
            day: date.day,
        }
    }
}

pub(super) fn format_iso_date(year: i32, month: u32, day: u32) -> String {
    let year = match year {
        0..=MAX_BASIC_ISO_YEAR => format!("{year:0width$}", width = BASIC_ISO_YEAR_DIGITS),
        year if year < 0 => format!(
            "-{:0width$}",
            year.unsigned_abs(),
            width = EXTENDED_ISO_YEAR_DIGITS
        ),
        year => format!("+{year:0width$}", width = EXTENDED_ISO_YEAR_DIGITS),
    };
    format!(
        "{year}-{month:0width$}-{day:0width$}",
        width = ISO_MONTH_DAY_DIGITS
    )
}
