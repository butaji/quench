//! Parses the numeric `YYYY-MM-DD` and `THH:mm:ss.sss[offset]` forms of Date strings.
use super::*;

/// The digits of an offset written as one run, `hhmm`: an hour field and a minute field.
const DATE_OFFSET_RUN_WIDTH: usize = DATE_OFFSET_FIELD_WIDTH * 2;

pub(super) fn parse_numeric_date_parts(
    date: &str,
    time: Option<&str>,
    strict: bool,
) -> Option<f64> {
    let (year, month, day, date_only_utc) = parse_date_part(date, strict)?;
    let Some(time) = time else {
        return Some(make_date_milliseconds(
            [f64::from(year), month - 1.0, day, 0.0, 0.0, 0.0, 0.0],
            date_only_utc,
        ));
    };
    let (clock, offset_minutes) = split_time_offset(time, strict)?;
    let (hour, minute, second, millisecond) = parse_clock(clock, strict)?;
    let mut components = [
        f64::from(year),
        month - 1.0,
        day,
        hour,
        minute,
        second,
        millisecond,
    ];
    let utc = if let Some(offset) = offset_minutes {
        components[MINUTE_COMPONENT] -= offset;
        true
    } else {
        false
    };
    Some(make_date_milliseconds(components, utc))
}

/// Year, month, day, and whether a date-only form with two-digit fields is UTC.
fn parse_date_part(date: &str, strict: bool) -> Option<(i32, f64, f64, bool)> {
    let year_width = if date.starts_with('+') || date.starts_with('-') {
        DATE_EXPANDED_YEAR_DIGITS + 1
    } else {
        DATE_YEAR_MINIMUM_WIDTH
    };
    let year_text = date.get(..year_width)?;
    let year = year_text.parse::<i32>().ok()?;
    if year_text == DATE_NEGATIVE_ZERO_YEAR_TEXT {
        return None;
    }
    let (month_text, day_text) = month_and_day_text(date.get(year_width..)?)?;
    let month = parse_date_digits(month_text, DATE_DAY_FIELD_WIDTH, strict)?;
    let day = parse_date_digits(day_text, DATE_DAY_FIELD_WIDTH, strict)?;
    if !(1.0..=MONTHS_PER_YEAR).contains(&month)
        || !(FIRST_DAY_OF_MONTH..=DATE_MAX_DAY_OF_MONTH).contains(&day)
    {
        return None;
    }
    let two_digit_fields =
        month_text.len() == DATE_DAY_FIELD_WIDTH && day_text.len() == DATE_DAY_FIELD_WIDTH;
    Some((year, month, day, two_digit_fields))
}

fn month_and_day_text(tail: &str) -> Option<(&str, &str)> {
    if tail.is_empty() {
        return Some((DATE_DEFAULT_MONTH_DAY_TEXT, DATE_DEFAULT_MONTH_DAY_TEXT));
    }
    let rest = tail.strip_prefix('-')?;
    Some(
        rest.split_once('-')
            .unwrap_or((rest, DATE_DEFAULT_MONTH_DAY_TEXT)),
    )
}

/// The clock text without its offset, and the offset in minutes when one is written.
fn split_time_offset(time: &str, strict: bool) -> Option<(&str, Option<f64>)> {
    if let Some(clock) = time.strip_suffix(['Z', 'z']) {
        return Some((clock, Some(0.0)));
    }
    if let Some(index) = time.rfind(['+', '-']) {
        let (clock, offset) = time.split_at(index);
        return Some((clock, Some(parse_date_offset(offset, strict)?)));
    }
    Some((time, None))
}

fn parse_clock(time: &str, strict: bool) -> Option<(f64, f64, f64, f64)> {
    let (hour, rest) = time.split_once(':')?;
    let (minute, rest) = rest
        .split_once(':')
        .unwrap_or((rest, DATE_DEFAULT_SECONDS_TEXT));
    let (second, fraction) = rest.split_once('.').unwrap_or((rest, "0"));
    let hour = parse_date_digits(hour, DATE_TIME_FIELD_WIDTH, strict)?;
    let minute = parse_date_digits(minute, DATE_TIME_FIELD_WIDTH, strict)?;
    let second = parse_date_digits(second, DATE_TIME_FIELD_WIDTH, strict)?;
    let millisecond = parse_date_fraction(fraction)?;
    if !clock_in_range(hour, minute, second, millisecond, fraction, strict) {
        return None;
    }
    Some((hour, minute, second, millisecond))
}

/// Hour 24 is only the end of a day: it admits no minutes, seconds or fraction.
fn clock_in_range(
    hour: f64,
    minute: f64,
    second: f64,
    millisecond: f64,
    fraction: &str,
    strict: bool,
) -> bool {
    if hour == HOURS_PER_DAY {
        return minute == 0.0
            && second == 0.0
            && millisecond == 0.0
            && !(strict && fraction.bytes().any(|byte| byte != b'0'));
    }
    hour < HOURS_PER_DAY
        && minute < f64::from(DATE_MINUTES_PER_HOUR)
        && second < f64::from(SECONDS_PER_MINUTE)
}

fn parse_date_offset(text: &str, strict: bool) -> Option<f64> {
    let sign = if text.starts_with('-') { -1.0 } else { 1.0 };
    let digits = text.get(1..)?;
    if !digits
        .bytes()
        .all(|byte| byte.is_ascii_digit() || byte == b':')
    {
        return None;
    }
    let (hour, minute) = offset_hour_minute(digits, strict)?;
    if strict && (hour >= HOURS_PER_DAY || minute >= f64::from(DATE_MINUTES_PER_HOUR)) {
        return None;
    }
    Some(sign * (hour * f64::from(DATE_MINUTES_PER_HOUR) + minute))
}

fn offset_hour_minute(digits: &str, strict: bool) -> Option<(f64, f64)> {
    if let Some((hour, minute)) = digits.split_once(':') {
        return Some((
            parse_date_digits(hour, DATE_OFFSET_FIELD_WIDTH, strict)?,
            parse_date_digits(minute, DATE_OFFSET_FIELD_WIDTH, strict)?,
        ));
    }
    if digits.len() == DATE_OFFSET_RUN_WIDTH
        || (!strict
            && digits.len() > DATE_OFFSET_FIELD_WIDTH
            && digits.len() < DATE_OFFSET_RUN_WIDTH)
    {
        let hour_width = digits.len() - DATE_OFFSET_FIELD_WIDTH;
        return Some((
            parse_date_digits(&digits[..hour_width], DATE_OFFSET_FIELD_WIDTH, strict)?,
            parse_date_digits(&digits[hour_width..], DATE_OFFSET_FIELD_WIDTH, true)?,
        ));
    }
    if !strict {
        return Some((
            parse_date_digits(digits, DATE_OFFSET_FIELD_WIDTH, false)?,
            0.0,
        ));
    }
    None
}
