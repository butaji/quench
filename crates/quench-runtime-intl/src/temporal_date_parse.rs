use crate::intl_prelude::*;
use crate::temporal_date::{IsoDate, checked_iso_date};

mod time_text;
use time_text::{
    has_empty_time_designator, has_excess_fraction, has_fractional_minutes, has_invalid_time,
    has_time_junk, has_utc_designator,
};

pub(crate) const DEFAULT_REFERENCE_ISO_YEAR: i32 = 1972;
const MAX_NON_ISO_MONTH_DAY_YEAR_MAGNITUDE: i32 = 271_821;
pub(crate) const ISO_YEAR_DIGITS: usize = 4;
pub(crate) const EXTENDED_YEAR_DIGITS: usize = 6;
pub(crate) const ISO_MONTH_DIGITS: usize = 2;
pub(crate) const ISO_DAY_DIGITS: usize = 2;
const COMPACT_ISO_TIME_SECONDS_DIGITS: usize = ISO_DAY_DIGITS * 3;
pub(crate) const MAX_FRACTION_DIGITS: usize = 9;
const TIME_FIELD_DIGITS: usize = 2;
const SECOND_FIELD_INDEX: usize = 2;
const COMPACT_TIME_MINUTE_END: usize = 2 * TIME_FIELD_DIGITS;
const COMPACT_TIME_SECOND_END: usize = 3 * TIME_FIELD_DIGITS;
const MAX_CLOCK_HOUR: u32 = 23;
const MAX_CLOCK_MINUTE: u32 = 59;
const MAX_CLOCK_SECOND: u32 = 59;
const MAX_LEAP_SECOND: u32 = 60;
pub(crate) const MAX_MONTH: u32 = 12;
pub(crate) const MAX_DAY: u32 = 31;

/// The text-level checks that reject a plain date string, in the order they are tried.
const PLAIN_DATE_STRING_REJECTIONS: [fn(&str) -> bool; 14] = [
    has_annotation_junk,
    has_uppercase_annotation_key,
    has_unknown_critical_annotation,
    has_invalid_calendar_annotation,
    has_multiple_time_zones,
    has_calendar_annotation_conflict,
    has_unicode_minus,
    has_time_junk,
    has_empty_time_designator,
    has_fractional_minutes,
    has_invalid_time,
    has_utc_designator,
    has_excess_fraction,
    has_invalid_offset,
];

pub(super) fn parse_plain_date_string(text: &str) -> Option<(IsoDate, CalendarId)> {
    if !valid_plain_date_string(text) {
        return None;
    }
    let calendar = parse_calendar_annotation(text)?;
    let date = parse_iso_date_part(date_part(text))?;
    Some((date, calendar))
}

pub(super) fn parse_plain_month_day_string(text: &str) -> Option<(IsoDate, CalendarId)> {
    if let Some(date) = parse_plain_date_string(text) {
        return Some(date);
    }
    let base = text.split('[').next().unwrap_or(text);
    let date = date_part(base);
    if has_uppercase_annotation_key(text) || has_annotation_junk(text) {
        return None;
    }
    let calendar = parse_calendar_identifier(text)?;
    let date = date.strip_prefix("--").unwrap_or(date);
    let (year, month, day, partial) = if let Some((month, day)) = parse_iso_month_day_part(date) {
        (None, month, day, true)
    } else {
        if has_full_date_disqualifier(text, base) {
            return None;
        }
        let (year, month, day) = parse_iso_month_day_from_full_date(date)?;
        (Some(year), month, day, false)
    };
    if partial && calendar != CalendarId::Iso8601 {
        return None;
    }
    if calendar != CalendarId::Iso8601
        && year.is_some_and(|year| year.abs() > MAX_NON_ISO_MONTH_DAY_YEAR_MAGNITUDE)
    {
        return None;
    }
    let date = checked_iso_date(DEFAULT_REFERENCE_ISO_YEAR, month as i32, day as i32)?;
    Some((date, calendar))
}

/// Text that a month-day string carrying a full date may not contain.
fn has_full_date_disqualifier(text: &str, base: &str) -> bool {
    base.contains(['T', 't', ' '])
        || has_unknown_critical_annotation(text)
        || has_invalid_calendar_annotation(text)
        || has_multiple_time_zones(text)
        || has_calendar_annotation_conflict(text)
        || has_invalid_offset(text)
}

pub(super) fn parse_calendar_identifier(text: &str) -> Option<CalendarId> {
    parse_calendar_annotation(text)
}

pub(super) fn parse_calendar_identifier_name(text: &str) -> Option<CalendarId> {
    temporal_calendar_alias(text)
}

pub(super) fn calendar_identifier_from_string(text: &str) -> Option<CalendarId> {
    if let Some(calendar) = parse_calendar_identifier_name(text) {
        return Some(calendar);
    }
    if let Some(calendar) = parse_calendar_identifier(text) {
        return Some(calendar);
    }
    if text.contains("-000000-") || text.contains("[u-ca=") {
        return None;
    }
    let base = text.split('[').next().unwrap_or(text);
    (base.chars().any(|ch| ch.is_ascii_digit())
        && base
            .chars()
            .all(|ch| ch.is_ascii_digit() || "-+Tt:., ".contains(ch)))
    .then_some(CalendarId::Iso8601)
}

fn parse_calendar_annotation(text: &str) -> Option<CalendarId> {
    let lower = text.to_ascii_lowercase();
    if let Some(calendar) = temporal_calendar_alias(&lower) {
        return Some(calendar);
    }
    if !valid_calendar_source(text) {
        return None;
    }
    match first_calendar_annotation(&lower) {
        Some(calendar) => temporal_calendar_alias(calendar),
        None => Some(CalendarId::Iso8601),
    }
}

fn temporal_calendar_alias(value: &str) -> Option<CalendarId> {
    let value = value.to_ascii_lowercase();
    let name = match value.as_str() {
        "islamicc" => "islamic-civil",
        "islamic" | "islamic-rgsa" => return None,
        "ethiopic-amete-alem" => "ethioaa",
        _ => value.as_str(),
    };
    CalendarId::from_spelling(name)
}

fn first_calendar_annotation(text: &str) -> Option<&str> {
    text.split('[').skip(1).find_map(|annotation| {
        annotation
            .strip_prefix("u-ca=")
            .or_else(|| annotation.strip_prefix("!u-ca="))
            .map(|value| value.split(']').next().unwrap_or(""))
    })
}

fn valid_calendar_source(text: &str) -> bool {
    let base = text.split('[').next().unwrap_or("");
    let date = date_part(base);
    let partial_date = date.strip_prefix("--").unwrap_or(date);
    parse_iso_date_part(date).is_some()
        || parse_iso_month_day_part(partial_date).is_some()
        || parse_iso_month_day_from_full_date(date).is_some()
        || parse_calendar_time(base).is_some()
        || parse_calendar_partial_date(date).is_some()
        || matches!(
            CalendarId::from_spelling(&text.to_ascii_lowercase()),
            Some(CalendarId::Iso8601 | CalendarId::Gregory)
        )
}

fn parse_calendar_time(text: &str) -> Option<()> {
    let time = text.strip_prefix(['T', 't'])?;
    let mut fields = time.split(':');
    let hour = parse_two_digits(fields.next()?)?;
    let minute = parse_two_digits(fields.next()?)?;
    let second = if let Some(second) = fields.next() {
        let (second, fraction) = second
            .split_once(['.', ','])
            .map_or((second, None), |(second, fraction)| {
                (second, Some(fraction))
            });
        if fraction.is_some_and(|fraction| {
            fraction.is_empty()
                || fraction.len() > MAX_FRACTION_DIGITS
                || !fraction.bytes().all(|byte| byte.is_ascii_digit())
        }) {
            return None;
        }
        parse_two_digits(second)?
    } else {
        0
    };
    if fields.next().is_some()
        || hour > MAX_CLOCK_HOUR
        || minute > MAX_CLOCK_MINUTE
        || second > MAX_CLOCK_SECOND
    {
        return None;
    }
    Some(())
}

fn parse_two_digits(value: &str) -> Option<u32> {
    (value.len() == ISO_MONTH_DIGITS && value.bytes().all(|byte| byte.is_ascii_digit()))
        .then(|| value.parse().ok())
        .flatten()
}

fn valid_plain_date_string(text: &str) -> bool {
    !PLAIN_DATE_STRING_REJECTIONS
        .iter()
        .any(|rejects| rejects(text))
        && parse_iso_date_part(date_part(text)).is_some()
}

fn has_calendar_annotation_conflict(text: &str) -> bool {
    text.contains("[!u-ca=") && text.matches("[u-ca=").count() > 0
}

fn has_unicode_minus(text: &str) -> bool {
    text.contains('−')
}

fn has_invalid_offset(text: &str) -> bool {
    let base = text.split('[').next().unwrap_or(text);
    let Some((_, time)) = base.split_once(['T', 't', ' ']) else {
        return false;
    };
    let offset_index = time
        .get(1..)
        .and_then(|tail| tail.find(['+', '-']).map(|index| index + 1));
    if let Some(index) = offset_index {
        let offset = &time[index..];
        if !quench_temporal::valid_date_time_offset(offset) {
            return true;
        }
    }
    text.split('[').skip(1).any(|annotation| {
        let annotation = annotation.split(']').next().unwrap_or(annotation);
        annotation.starts_with(['+', '-']) && !quench_temporal::valid_timezone_offset(annotation)
    })
}

fn parse_iso_date_part(date: &str) -> Option<IsoDate> {
    if date.len() == ISO_YEAR_DIGITS + ISO_MONTH_DIGITS + ISO_DAY_DIGITS
        && date.bytes().all(|byte| byte.is_ascii_digit())
    {
        return parse_basic_iso_date(date);
    }
    if date.len() == 1 + EXTENDED_YEAR_DIGITS + ISO_MONTH_DIGITS + ISO_DAY_DIGITS
        && date.starts_with(['+', '-'])
        && date[1..].bytes().all(|byte| byte.is_ascii_digit())
    {
        return parse_signed_extended_iso_date(date);
    }
    parse_hyphenated_iso_date(date)
}

/// `YYYYMMDD`.
fn parse_basic_iso_date(date: &str) -> Option<IsoDate> {
    checked_iso_date(
        date[..ISO_YEAR_DIGITS].parse().ok()?,
        date[ISO_YEAR_DIGITS..ISO_YEAR_DIGITS + ISO_MONTH_DIGITS]
            .parse()
            .ok()?,
        date[ISO_YEAR_DIGITS + ISO_MONTH_DIGITS..].parse().ok()?,
    )
}

/// `+YYYYYYMMDD` or `-YYYYYYMMDD`.
fn parse_signed_extended_iso_date(date: &str) -> Option<IsoDate> {
    let year = date[..=EXTENDED_YEAR_DIGITS].parse::<i32>().ok()?;
    if year == 0 {
        return None;
    }
    let month_start = 1 + EXTENDED_YEAR_DIGITS;
    let day_start = month_start + ISO_MONTH_DIGITS;
    checked_iso_date(
        year,
        date[month_start..day_start].parse().ok()?,
        date[day_start..].parse().ok()?,
    )
}

/// `YYYY-MM-DD`, with the extended year forms `+YYYYYY-MM-DD`, `-YYYYYY-MM-DD` and `-YYYYYY`
/// written with a leading empty field.
fn parse_hyphenated_iso_date(date: &str) -> Option<IsoDate> {
    let fields = date.split('-').collect::<Vec<_>>();
    let (year, month, day) = match fields.as_slice() {
        [year, month, day]
            if (year.len() == ISO_YEAR_DIGITS
                || (year.len() == EXTENDED_YEAR_DIGITS + 1 && year.starts_with('+')))
                && has_month_and_day_widths(month, day) =>
        {
            (
                year.parse::<i32>().ok()?,
                (*month).parse().ok()?,
                (*day).parse().ok()?,
            )
        }
        [year, month, day]
            if year.len() == EXTENDED_YEAR_DIGITS + 1
                && year.starts_with('-')
                && has_month_and_day_widths(month, day) =>
        {
            (
                negative_year(year)?,
                (*month).parse().ok()?,
                (*day).parse().ok()?,
            )
        }
        ["", year, month, day]
            if year.len() == EXTENDED_YEAR_DIGITS && has_month_and_day_widths(month, day) =>
        {
            (
                negative_year(&format!("-{year}"))?,
                (*month).parse().ok()?,
                (*day).parse().ok()?,
            )
        }
        _ => return None,
    };
    checked_iso_date(year, month, day)
}

fn has_month_and_day_widths(month: &str, day: &str) -> bool {
    month.len() == ISO_MONTH_DIGITS && day.len() == ISO_DAY_DIGITS
}

/// A year written with its minus sign, which must not be zero.
fn negative_year(signed_year: &str) -> Option<i32> {
    let year = signed_year.parse::<i32>().ok()?;
    if year == 0 {
        return None;
    }
    Some(year)
}

fn parse_calendar_partial_date(date: &str) -> Option<()> {
    let date = date.strip_prefix("--").unwrap_or(date);
    let fields = date.split('-').collect::<Vec<_>>();
    match fields.as_slice() {
        [month, day] if month.len() == ISO_MONTH_DIGITS && day.len() == ISO_DAY_DIGITS => {
            let month = month.parse::<u32>().ok()?;
            let day = day.parse::<u32>().ok()?;
            if (1..=MAX_MONTH).contains(&month) && (1..=MAX_DAY).contains(&day) {
                Some(())
            } else {
                None
            }
        }
        [year, month] if year.len() == ISO_YEAR_DIGITS && month.len() == ISO_MONTH_DIGITS => {
            let month = month.parse::<u32>().ok()?;
            (1..=MAX_MONTH).contains(&month).then_some(())
        }
        _ => None,
    }
}

fn parse_iso_month_day_part(date: &str) -> Option<(u32, u32)> {
    if date.len() == ISO_MONTH_DIGITS + ISO_DAY_DIGITS
        && date.bytes().all(|byte| byte.is_ascii_digit())
    {
        return Some((
            date[..ISO_MONTH_DIGITS].parse().ok()?,
            date[ISO_MONTH_DIGITS..].parse().ok()?,
        ));
    }
    let fields = date.split('-').collect::<Vec<_>>();
    let [month, day] = fields.as_slice() else {
        return None;
    };
    if !has_month_and_day_widths(month, day) {
        return None;
    }
    Some((month.parse().ok()?, day.parse().ok()?))
}

fn parse_iso_month_day_from_full_date(date: &str) -> Option<(i32, u32, u32)> {
    let fields = date.split('-').collect::<Vec<_>>();
    let (year, month, day) = if date.len() == ISO_YEAR_DIGITS + ISO_MONTH_DIGITS + ISO_DAY_DIGITS
        && date.bytes().all(|byte| byte.is_ascii_digit())
    {
        (
            date[..ISO_YEAR_DIGITS].parse().ok()?,
            &date[ISO_YEAR_DIGITS..ISO_YEAR_DIGITS + ISO_MONTH_DIGITS],
            &date[ISO_YEAR_DIGITS + ISO_MONTH_DIGITS..],
        )
    } else if date.len() == EXTENDED_YEAR_DIGITS + ISO_MONTH_DIGITS + ISO_DAY_DIGITS + 1
        && date.starts_with(['+', '-'])
        && date[1..].bytes().all(|byte| byte.is_ascii_digit())
    {
        (
            date[..=EXTENDED_YEAR_DIGITS].parse().ok()?,
            &date[1 + EXTENDED_YEAR_DIGITS..1 + EXTENDED_YEAR_DIGITS + ISO_MONTH_DIGITS],
            &date[1 + EXTENDED_YEAR_DIGITS + ISO_MONTH_DIGITS..],
        )
    } else {
        hyphenated_year_month_day(&fields)?
    };
    if year == 0 || !has_month_and_day_widths(month, day) {
        return None;
    }
    Some((year, month.parse().ok()?, day.parse().ok()?))
}

/// The year, month and day text of a hyphenated date, with the year parsed.
fn hyphenated_year_month_day<'a>(fields: &[&'a str]) -> Option<(i32, &'a str, &'a str)> {
    match fields {
        [year, month, day] if year.len() == ISO_YEAR_DIGITS => {
            Some((year.parse::<i32>().ok()?, *month, *day))
        }
        [year, month, day]
            if year.len() == EXTENDED_YEAR_DIGITS + 1 && year.starts_with(['+', '-']) =>
        {
            Some((year.parse::<i32>().ok()?, *month, *day))
        }
        ["", year, month, day] if year.len() == EXTENDED_YEAR_DIGITS => {
            Some((format!("-{year}").parse::<i32>().ok()?, *month, *day))
        }
        _ => None,
    }
}

fn date_part(text: &str) -> &str {
    text.split(['T', 't', ' ', '[']).next().unwrap_or(text)
}

fn has_uppercase_annotation_key(text: &str) -> bool {
    text.split('[')
        .skip(1)
        .filter(|part| part.contains('='))
        .any(|part| {
            part.split('=')
                .next()
                .is_some_and(|key| key.chars().any(|ch| ch.is_ascii_uppercase()))
        })
}

fn has_unknown_critical_annotation(text: &str) -> bool {
    text.split('[')
        .skip(1)
        .any(|part| part.starts_with('!') && part.contains('=') && !part.starts_with("!u-ca="))
}

fn has_invalid_calendar_annotation(text: &str) -> bool {
    first_calendar_annotation(text).is_some_and(|value| temporal_calendar_alias(value).is_none())
}

fn has_annotation_junk(text: &str) -> bool {
    let mut remainder = text;
    while let Some(open) = remainder.find('[') {
        let after_open = &remainder[open + 1..];
        let Some(close) = after_open.find(']') else {
            return true;
        };
        let after_close = &after_open[close + 1..];
        if !after_close.is_empty() && !after_close.starts_with('[') {
            return true;
        }
        remainder = after_close;
    }
    false
}

fn has_multiple_time_zones(text: &str) -> bool {
    text.split('[')
        .skip(1)
        .filter(|part| !part.contains('=') && !part.is_empty())
        .count()
        > 1
}
