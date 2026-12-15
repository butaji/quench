//! Date string parsing: the digit, fraction and text fields a date string is read through.

use super::*;

pub(super) fn parse_date_string(text: &str) -> f64 {
    // Only an ISO date (digits and signs) before the time separator commits
    // to the strict ISO time form; a 't' inside a word such as "August" does not.
    let iso_date = |date: &str| {
        !date.is_empty()
            && date
                .bytes()
                .all(|byte| byte.is_ascii_digit() || matches!(byte, b'+' | b'-'))
    };
    let (date, time, strict) = if let Some((date, time)) = text
        .split_once(['T', 't'])
        .filter(|(date, _)| iso_date(date))
    {
        (date, Some(time), true)
    } else if let Some((date, time)) = text.split_once(' ') {
        (date, Some(time), false)
    } else {
        (text, None, false)
    };
    if let Some(milliseconds) = parse_numeric_date_parts(date, time, strict) {
        return milliseconds;
    }
    // An ISO time form cannot fall back to permissive legacy parsing.
    if strict {
        return f64::NAN;
    }
    let Some((components, utc_offset)) = legacy_parse::parse_legacy_date(text) else {
        return f64::NAN;
    };
    match utc_offset {
        Some(offset) => time_clip(make_date_milliseconds(components, true) - offset as f64),
        None => make_date_milliseconds(components, false),
    }
}

pub(super) fn parse_date_digits(
    text: &str,
    maximum_width: usize,
    exact_width: bool,
) -> Option<f64> {
    if text.is_empty()
        || text.len() > maximum_width
        || (exact_width && text.len() != maximum_width)
        || !text.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    text.parse().ok()
}

pub(super) fn parse_date_fraction(text: &str) -> Option<f64> {
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let value = text
        .bytes()
        .take(crate::units::MILLISECOND_DIGITS)
        .fold(0.0, |value, byte| {
            value * DATE_FRACTION_RADIX + f64::from(byte - b'0')
        });
    Some(
        value
            * DATE_FRACTION_RADIX.powi(
                (crate::units::MILLISECOND_DIGITS - text.len().min(crate::units::MILLISECOND_DIGITS))
                    as i32,
            ),
    )
}
