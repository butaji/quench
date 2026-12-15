use super::*;
use quench_temporal::Overflow;

const REFERENCE_YEAR_START: i32 = 1_932;
const REFERENCE_YEAR_END: i32 = 1_972;
const REFERENCE_MONTH_DAY_LIMIT: u32 = 31;
const THIRTY_DAY_MONTH_LENGTH: u32 = 30;
/// How many leading months of a fixed-length calendar have thirty days; the last has fewer.
const FIXED_THIRTY_DAY_MONTHS: u32 = 12;
const LUNISOLAR_REFERENCE_YEARS: &[(&str, u32, i32)] = &[
    ("M01L", 30, 1_970),
    ("M03L", 30, 1_955),
    ("M04L", 30, 1_944),
    ("M05L", 30, 1_952),
    ("M06L", 30, 1_941),
    ("M07L", 30, 1_938),
    ("M09L", 1, 2_014),
    ("M09L", 29, 2_014),
    ("M10L", 1, 1_984),
    ("M10L", 29, 1_984),
    ("M11L", 1, 2_033),
    ("M11L", 29, 2_034),
];

/// Where a month's first day falls in the ISO calendar, with the month's length.
struct MonthAnchor {
    days_in_month: u32,
    calendar_year: i32,
    iso_year: i32,
    iso_month: u32,
    iso_day: u32,
}

pub fn calendar_reference_date_from_code(
    code: &str,
    day: u32,
    calendar: CalendarId,
    overflow: Overflow,
) -> Option<(i32, u32, u32)> {
    if let Some(year) = lunisolar_reference_year(code, day, calendar) {
        if let Some(date) = calendar_iso_date_for_code(year, code, day, calendar) {
            return Some(date);
        }
        if overflow == Overflow::Constrain {
            return constrained_regular_month_reference(code, day, calendar, Overflow::Constrain);
        }
    }
    let exact = find_iso_date(reference_dates_rev(), calendar, |fields| {
        fields.month_code == code && fields.day == day
    });
    if exact.is_some() || overflow == Overflow::Reject {
        return exact;
    }
    constrained_reference(code, day, calendar, overflow)
}

fn constrained_reference(
    code: &str,
    day: u32,
    calendar: CalendarId,
    overflow: Overflow,
) -> Option<(i32, u32, u32)> {
    let Some(anchor) = month_anchor(code, calendar) else {
        return constrained_regular_month_reference(code, day, calendar, overflow);
    };
    if day >= THIRTY_DAY_MONTH_LENGTH
        && anchor.days_in_month < THIRTY_DAY_MONTH_LENGTH
        && matches!(calendar, CalendarId::Chinese | CalendarId::Dangi)
        && code.ends_with('L')
    {
        return constrained_regular_month_reference(code, day, calendar, overflow);
    }
    let days_in_month = fixed_month_length(calendar, code).unwrap_or(anchor.days_in_month);
    let target_day = day.min(days_in_month);
    if let Some(date) = find_iso_date(reference_dates_rev(), calendar, |fields| {
        fields.month_code == code && fields.day == target_day
    }) {
        return Some(date);
    }
    anchored_date(&anchor, target_day)
}

/// The reference-window month with the most days, latest calendar year on ties.
fn month_anchor(code: &str, calendar: CalendarId) -> Option<MonthAnchor> {
    (REFERENCE_YEAR_START..=REFERENCE_YEAR_END)
        .flat_map(|year| {
            (FIRST_MONTH_OF_YEAR..=ISO_MONTHS_PER_YEAR)
                .filter_map(move |month| first_day_anchor(year, month, code, calendar))
        })
        .max_by_key(|anchor| (anchor.days_in_month, anchor.calendar_year))
}

fn first_day_anchor(
    iso_year: i32,
    iso_month: u32,
    code: &str,
    calendar: CalendarId,
) -> Option<MonthAnchor> {
    (FIRST_DAY_OF_MONTH_VALUE..=REFERENCE_MONTH_DAY_LIMIT).find_map(|iso_day| {
        let fields = calendar_fields_from_iso(iso_year, iso_month, iso_day, calendar)?;
        (fields.month_code == code && fields.day == FIRST_DAY_OF_MONTH_VALUE).then_some(
            MonthAnchor {
                days_in_month: fields.days_in_month,
                calendar_year: fields.year,
                iso_year,
                iso_month,
                iso_day,
            },
        )
    })
}

fn anchored_date(anchor: &MonthAnchor, target_day: u32) -> Option<(i32, u32, u32)> {
    let first_day = quench_temporal::days_from_civil(quench_temporal::IsoDate {
        year: anchor.iso_year,
        month: anchor.iso_month,
        day: anchor.iso_day,
    });
    let date = quench_temporal::civil_from_days(
        first_day + i64::from(target_day.saturating_sub(FIRST_DAY_OF_MONTH_VALUE)),
    )?;
    Some((date.year, date.month, date.day))
}

/// Every ISO date in the reference window, latest first.
fn reference_dates_rev() -> impl Iterator<Item = (i32, u32, u32)> {
    (REFERENCE_YEAR_START..=REFERENCE_YEAR_END)
        .rev()
        .flat_map(|year| {
            (FIRST_MONTH_OF_YEAR..=ISO_MONTHS_PER_YEAR)
                .rev()
                .flat_map(move |month| {
                    (FIRST_DAY_OF_MONTH_VALUE..=REFERENCE_MONTH_DAY_LIMIT)
                        .rev()
                        .map(move |iso_day| (year, month, iso_day))
                })
        })
}

/// Every ISO date in one year, earliest first.
fn year_dates(year: i32) -> impl Iterator<Item = (i32, u32, u32)> {
    (FIRST_MONTH_OF_YEAR..=ISO_MONTHS_PER_YEAR).flat_map(move |month| {
        (FIRST_DAY_OF_MONTH_VALUE..=REFERENCE_MONTH_DAY_LIMIT)
            .map(move |iso_day| (year, month, iso_day))
    })
}

fn find_iso_date(
    mut dates: impl Iterator<Item = (i32, u32, u32)>,
    calendar: CalendarId,
    mut matches: impl FnMut(&CalendarDate) -> bool,
) -> Option<(i32, u32, u32)> {
    dates.find(|&(year, month, iso_day)| {
        calendar_fields_from_iso(year, month, iso_day, calendar)
            .is_some_and(|fields| matches(&fields))
    })
}

fn calendar_iso_date_for_code(
    year: i32,
    code: &str,
    day: u32,
    calendar: CalendarId,
) -> Option<(i32, u32, u32)> {
    find_iso_date(year_dates(year), calendar, |fields| {
        fields.month_code == code && fields.day == day
    })
}

fn lunisolar_reference_year(code: &str, day: u32, calendar: CalendarId) -> Option<i32> {
    matches!(calendar, CalendarId::Chinese | CalendarId::Dangi)
        .then(|| {
            LUNISOLAR_REFERENCE_YEARS
                .iter()
                .find_map(|(candidate_code, candidate_day, year)| {
                    (*candidate_code == code && *candidate_day == day).then_some(*year)
                })
        })
        .flatten()
}

fn constrained_regular_month_reference(
    code: &str,
    day: u32,
    calendar: CalendarId,
    overflow: Overflow,
) -> Option<(i32, u32, u32)> {
    (overflow == Overflow::Constrain && matches!(calendar, CalendarId::Chinese | CalendarId::Dangi))
        .then(|| code.strip_suffix('L'))
        .flatten()
        .and_then(|regular| {
            calendar_reference_date_from_code(regular, day, calendar, Overflow::Constrain)
        })
}

fn fixed_month_length(calendar: CalendarId, code: &str) -> Option<u32> {
    let month = code.strip_prefix('M')?.parse::<u32>().ok()?;
    (matches!(
        calendar,
        CalendarId::Coptic | CalendarId::Ethiopic | CalendarId::EthiopicAmeteAlem
    ) && month <= FIXED_THIRTY_DAY_MONTHS)
        .then_some(THIRTY_DAY_MONTH_LENGTH)
}
