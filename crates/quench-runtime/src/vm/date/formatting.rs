//! Date text: the ISO, date, time and `toString` renderings of time values.

use super::*;

pub(super) fn format_date_iso(milliseconds: f64) -> Option<String> {
    let parts = date_parts_utc(milliseconds)?;
    Some(format!(
        "{}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        format_iso_year(i64::from(parts.year)),
        parts.month + 1,
        parts.day,
        parts.hour,
        parts.minute,
        parts.second,
        parts.millisecond,
    ))
}

fn format_iso_year(year: i64) -> String {
    if (0..=ISO_YEAR_MAX).contains(&year) {
        format!("{year:04}")
    } else if year < 0 {
        format!(
            "-{:0width$}",
            year.unsigned_abs(),
            width = ISO_EXTENDED_YEAR_WIDTH
        )
    } else {
        format!("+{year:0width$}", width = ISO_EXTENDED_YEAR_WIDTH)
    }
}

pub(super) fn format_date_string(milliseconds: f64) -> String {
    let Some(date) = date_local(milliseconds) else {
        return "Invalid Date".into();
    };
    let offset = date.offset().fix().local_minus_utc() / SECONDS_PER_MINUTE;
    let offset_sign = if offset < 0 { '-' } else { '+' };
    let time_zone_name = local_timezone_abbreviation(milliseconds)
        .map(|name| format!(" ({name})"))
        .unwrap_or_default();
    format!(
        "{} {} {:0day_width$} {} {:0time_width$}:{:0time_width$}:{:0time_width$} GMT{}{:0offset_width$}{:0offset_width$}{}",
        DATE_WEEKDAYS[date.weekday().num_days_from_sunday() as usize],
        DATE_MONTHS[date.month0() as usize],
        date.day(),
        display_date_year(date.year()),
        date.hour(),
        date.minute(),
        date.second(),
        offset_sign,
        offset.unsigned_abs() / DATE_MINUTES_PER_HOUR,
        offset.unsigned_abs() % DATE_MINUTES_PER_HOUR,
        time_zone_name,
        day_width = DATE_DAY_FIELD_WIDTH,
        time_width = DATE_TIME_FIELD_WIDTH,
        offset_width = DATE_OFFSET_FIELD_WIDTH,
    )
}

pub(super) fn format_date_date_string(milliseconds: f64) -> String {
    let Some(date) = date_local(milliseconds) else {
        return "Invalid Date".into();
    };
    format!(
        "{} {} {:02} {}",
        DATE_WEEKDAYS[date.weekday().num_days_from_sunday() as usize],
        DATE_MONTHS[date.month0() as usize],
        date.day(),
        display_date_year(date.year()),
    )
}

pub(super) fn format_date_time_string(milliseconds: f64) -> String {
    let Some(date) = date_local(milliseconds) else {
        return "Invalid Date".into();
    };
    let offset = date.offset().fix().local_minus_utc() / SECONDS_PER_MINUTE;
    let sign = if offset < 0 { '-' } else { '+' };
    format!(
        "{:02}:{:02}:{:02} GMT{sign}{:02}{:02}",
        date.hour(),
        date.minute(),
        date.second(),
        offset.unsigned_abs() / DATE_MINUTES_PER_HOUR,
        offset.unsigned_abs() % DATE_MINUTES_PER_HOUR,
    )
}

fn display_date_year(year: i32) -> String {
    if year < 0 {
        format!(
            "-{:0width$}",
            year.unsigned_abs(),
            width = DATE_YEAR_MINIMUM_WIDTH
        )
    } else {
        format!("{:0width$}", year, width = DATE_YEAR_MINIMUM_WIDTH)
    }
}
