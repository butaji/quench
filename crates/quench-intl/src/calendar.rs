use icu_calendar::{
    AnyCalendar, AnyCalendarKind, Date,
    types::{Month, YearInfo},
};
use quench_temporal::Overflow;

mod arithmetic;
mod endpoints;
mod eras;
mod reference;

pub use arithmetic::{
    calendar_date_add, calendar_date_difference, calendar_date_to_iso_with_overflow,
};
use endpoints::{
    temporal_endpoint_fields, temporal_endpoint_month, temporal_year_month_edge_date,
    temporal_year_month_edge_fields,
};
pub use eras::calendar_year_from_era;
pub use reference::calendar_reference_date_from_code;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalendarDate {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub month_code: String,
    pub related_year: Option<i32>,
    pub cyclic_year: Option<u8>,
    pub era: Option<String>,
    pub era_year: Option<i32>,
    pub day_of_year: u32,
    pub days_in_month: u32,
    pub days_in_year: u32,
    pub months_in_year: u32,
    pub is_leap_year: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalendarDifferenceUnit {
    Years,
    Months,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalendarDifferenceDirection {
    Until,
    Since,
}

pub const MAX_CALENDAR_MONTHS_PER_YEAR: u32 = 13;

const FIRST_DAY_OF_MONTH: u8 = 1;
const FIRST_MONTH_OF_YEAR: u32 = 1;
const FIRST_DAY_OF_MONTH_VALUE: u32 = 1;
const ISO_MONTHS_PER_YEAR: u32 = 12;
const DAYS_PER_COMMON_YEAR: u32 = 365;
const GREGORIAN_LEAP_YEAR_DAYS: u32 = 366;
const ETHIOPIC_AMETE_ALEM_YEAR_OFFSET: i32 = 5_500;
const JAPANESE_REIWA_YEAR_OFFSET: i32 = 2_018;
const JAPANESE_HEISEI_YEAR_OFFSET: i32 = 1_988;
const JAPANESE_SHOWA_YEAR_OFFSET: i32 = 1_925;
const JAPANESE_TAISHO_YEAR_OFFSET: i32 = 1_911;
const JAPANESE_MEIJI_YEAR_OFFSET: i32 = 1_867;
/// The first ISO year of the Reiwa era, which began on 2019-05-01.
const JAPANESE_REIWA_START_ISO_YEAR: i32 = 2_019;
/// The digits in a month code's number, as in `M05`.
const MONTH_CODE_NUMBER_DIGITS: usize = 2;

/// Calendar identifier to the ICU calendar kind that computes it.
const CALENDAR_KINDS: &[(&str, AnyCalendarKind)] = &[
    ("buddhist", AnyCalendarKind::Buddhist),
    ("chinese", AnyCalendarKind::Chinese),
    ("coptic", AnyCalendarKind::Coptic),
    ("dangi", AnyCalendarKind::Dangi),
    ("ethiopic", AnyCalendarKind::Ethiopian),
    ("ethioaa", AnyCalendarKind::EthiopianAmeteAlem),
    ("gregory", AnyCalendarKind::Gregorian),
    ("hebrew", AnyCalendarKind::Hebrew),
    ("indian", AnyCalendarKind::Indian),
    ("islamic-civil", AnyCalendarKind::HijriTabularTypeIIFriday),
    ("islamic-tbla", AnyCalendarKind::HijriTabularTypeIIThursday),
    ("islamic-umalqura", AnyCalendarKind::HijriUmmAlQura),
    ("japanese", AnyCalendarKind::Japanese),
    ("persian", AnyCalendarKind::Persian),
    ("roc", AnyCalendarKind::Roc),
];

pub fn calendar_fields_from_iso(
    year: i32,
    month: u32,
    day: u32,
    calendar: &str,
) -> Option<CalendarDate> {
    if matches!(calendar, "iso8601" | "gregory") {
        return gregorian_fields(year, month, day, calendar == "gregory");
    }
    temporal_year_month_edge_fields(year, month, day, calendar)
        .or_else(|| temporal_endpoint_fields(year, month, day, calendar))
        .or_else(|| icu_calendar_fields(year, month, day, calendar))
}

fn gregorian_fields(year: i32, month: u32, day: u32, has_era: bool) -> Option<CalendarDate> {
    let is_leap_year = quench_temporal::is_leap_year(year);
    Some(CalendarDate {
        year,
        month,
        day,
        month_code: format!("M{month:02}"),
        related_year: None,
        cyclic_year: None,
        era: has_era.then(|| if year > 0 { "ce" } else { "bce" }.into()),
        era_year: has_era.then_some(if year > 0 { year } else { 1 - year }),
        day_of_year: iso_day_of_year(year, month, day)?,
        days_in_month: quench_temporal::days_in_month(year, month)?,
        days_in_year: if is_leap_year {
            GREGORIAN_LEAP_YEAR_DAYS
        } else {
            DAYS_PER_COMMON_YEAR
        },
        months_in_year: ISO_MONTHS_PER_YEAR,
        is_leap_year,
    })
}

fn icu_calendar_fields(year: i32, month: u32, day: u32, calendar: &str) -> Option<CalendarDate> {
    let kind = calendar_kind(calendar)?;
    let date = Date::try_new_iso(year, month.try_into().ok()?, day.try_into().ok()?)
        .ok()?
        .to_calendar(AnyCalendar::new(kind));
    let years = icu_year_fields(calendar, year, date.year());
    Some(CalendarDate {
        year: years.year,
        month: u32::from(date.month().ordinal),
        day: u32::from(date.day_of_month().0),
        month_code: date.month().to_input().code().0.to_string(),
        related_year: years.related_year,
        cyclic_year: years.cyclic_year,
        era: years.era,
        era_year: years.era_year,
        day_of_year: u32::from(date.day_of_year().0),
        days_in_month: u32::from(date.days_in_month()),
        days_in_year: u32::from(date.days_in_year()),
        months_in_year: u32::from(date.months_in_year()),
        is_leap_year: date.is_in_leap_year(),
    })
}

struct YearFields {
    year: i32,
    related_year: Option<i32>,
    cyclic_year: Option<u8>,
    era: Option<String>,
    era_year: Option<i32>,
}

fn icu_year_fields(calendar: &str, iso_year: i32, info: YearInfo) -> YearFields {
    match info {
        YearInfo::Era(value) => YearFields {
            year: icu_era_year(calendar, iso_year, value.era.as_str(), value.year),
            related_year: None,
            cyclic_year: None,
            era: Some(value.era.as_str().to_owned()),
            era_year: Some(value.year),
        },
        YearInfo::Cyclic(value) => YearFields {
            year: value.related_iso,
            related_year: Some(value.related_iso),
            cyclic_year: Some(value.year),
            era: None,
            era_year: None,
        },
        _ => YearFields {
            year: iso_year,
            related_year: None,
            cyclic_year: None,
            era: None,
            era_year: None,
        },
    }
}

/// The calendar year an ICU era year denotes in Quench's year numbering.
fn icu_era_year(calendar: &str, iso_year: i32, era: &str, era_year: i32) -> i32 {
    if calendar == "ethiopic" && era == "aa" {
        era_year - ETHIOPIC_AMETE_ALEM_YEAR_OFFSET
    } else if (calendar == "gregory" && era == "bce")
        || (calendar == "roc" && era == "broc")
        || (calendar.starts_with("islamic") && era == "bh")
    {
        1 - era_year
    } else if calendar == "japanese" {
        iso_year
    } else {
        era_year
    }
}

fn iso_day_of_year(year: i32, month: u32, day: u32) -> Option<u32> {
    let current = quench_temporal::days_from_civil(quench_temporal::IsoDate { year, month, day });
    let start = quench_temporal::days_from_civil(quench_temporal::IsoDate {
        year,
        month: FIRST_MONTH_OF_YEAR,
        day: FIRST_DAY_OF_MONTH_VALUE,
    });
    u32::try_from(
        current
            .checked_sub(start)?
            .checked_add(i64::from(FIRST_DAY_OF_MONTH_VALUE))?,
    )
    .ok()
}

pub fn calendar_date_to_iso(
    year: i32,
    month: u32,
    day: u32,
    calendar: &str,
) -> Option<(i32, u32, u32)> {
    calendar_date_to_iso_with_overflow(year, month, day, calendar, Overflow::Reject)
}

pub fn calendar_year_month_reference_date(
    year: i32,
    month: u32,
    calendar: &str,
    overflow: Overflow,
) -> Option<(i32, u32, u32)> {
    temporal_year_month_edge_date(year, month, calendar).or_else(|| {
        calendar_date_to_iso_with_overflow(
            year,
            month,
            FIRST_DAY_OF_MONTH_VALUE,
            calendar,
            overflow,
        )
    })
}

pub fn calendar_month_from_code(year: i32, code: &str, calendar: &str) -> Option<u32> {
    if let Some(month) = temporal_endpoint_month(year, code, calendar) {
        return Some(month);
    }
    let kind = calendar_kind(calendar)?;
    let (number, leap) = parse_month_code(code)?;
    let month = u32::from(number);
    if number == 0
        || month > MAX_CALENDAR_MONTHS_PER_YEAR
        || leap && !matches!(calendar, "chinese" | "dangi" | "hebrew")
    {
        return None;
    }
    if month == MAX_CALENDAR_MONTHS_PER_YEAR
        && !leap
        && matches!(calendar, "coptic" | "ethiopic" | "ethioaa")
    {
        return Some(month);
    }
    let month_code = if leap {
        Month::leap(number)
    } else {
        Month::new(number)
    }
    .code();
    #[allow(deprecated)]
    let date = Date::try_new_from_codes(
        None,
        year,
        month_code,
        FIRST_DAY_OF_MONTH,
        AnyCalendar::new(kind),
    )
    .ok()?;
    (date.month().to_input().code().0 == code).then_some(u32::from(date.month().ordinal))
}

/// Splits a month code such as `M05` or `M05L` into its number and leap flag.
fn parse_month_code(code: &str) -> Option<(u8, bool)> {
    let digits = code.strip_prefix('M')?;
    let (digits, leap) = digits
        .strip_suffix('L')
        .map_or((digits, false), |digits| (digits, true));
    if digits.len() != MONTH_CODE_NUMBER_DIGITS || !digits.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    Some((digits.parse::<u8>().ok()?, leap))
}

pub fn calendar_month_code_for_ordinal(year: i32, ordinal: u32, calendar: &str) -> Option<String> {
    let kind = calendar_kind(calendar)?;
    (FIRST_MONTH_OF_YEAR..=MAX_CALENDAR_MONTHS_PER_YEAR).find_map(|number| {
        [Month::new(number as u8), Month::leap(number as u8)]
            .into_iter()
            .find_map(|month| {
                let date = Date::try_new(
                    year.into(),
                    month,
                    FIRST_DAY_OF_MONTH,
                    AnyCalendar::new(kind),
                )
                .ok()?;
                (u32::from(date.month().ordinal) == ordinal)
                    .then(|| date.month().to_input().code().0.to_string())
            })
    })
}

pub fn calendar_days_in_month_for_code(year: i32, code: &str, calendar: &str) -> Option<u32> {
    let kind = calendar_kind(calendar)?;
    let month_number = code
        .strip_suffix('L')
        .unwrap_or(code)
        .strip_prefix('M')?
        .parse::<u8>()
        .ok()?;
    let month = if code.ends_with('L') {
        Month::leap(month_number)
    } else {
        Month::new(month_number)
    };
    Date::try_new(
        year.into(),
        month,
        FIRST_DAY_OF_MONTH,
        AnyCalendar::new(kind),
    )
    .ok()
    .map(|date| u32::from(date.days_in_month()))
}

pub fn calendar_uses_eras(calendar: &str) -> bool {
    calendar_kind(calendar).is_some() && !matches!(calendar, "chinese" | "dangi")
}

fn calendar_kind(calendar: &str) -> Option<AnyCalendarKind> {
    CALENDAR_KINDS
        .iter()
        .find_map(|(name, kind)| (*name == calendar).then_some(*kind))
}
