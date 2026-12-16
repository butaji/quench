//! The clock and offset splitting of ISO zoned date-time text: the time, its fraction and its offset.
use super::*;
use crate::temporal_date_parse::parse_two_digits;

/// Splits the time part from its trailing offset, returning the offset text and whether the
/// time was marked with a `Z` designator.
pub(super) fn split_time_and_offset(time: &str) -> Option<(&str, Option<&str>, bool)> {
    if let Some(time) = time.strip_suffix(['Z', 'z']) {
        Some((time, Some(UTC_OFFSET_TEXT), true))
    } else if let Some(index) = time.get(1..)?.find(['+', '-']).map(|index| index + 1) {
        Some((&time[..index], Some(&time[index..]), false))
    } else {
        Some((time, None, false))
    }
}

/// Splits a clock from its fraction, rejecting an empty, over-long, or non-digit fraction.
pub(super) fn split_clock_and_fraction(time: &str) -> Option<(&str, Option<&str>)> {
    let (clock, fraction) = time
        .split_once(['.', ','])
        .map_or((time, None), |(clock, fraction)| (clock, Some(fraction)));
    if fraction.is_some_and(|fraction| {
        fraction.is_empty()
            || fraction.len() > MAX_FRACTION_DIGITS
            || !quench_temporal::all_digits(fraction)
    }) {
        return None;
    }
    Some((clock, fraction))
}

/// The hour, minute, and second of a clock in either the extended `hh:mm[:ss]` or the basic
/// `hh[mm[ss]]` form.
pub(super) fn parse_clock_fields(clock: &str, fraction: Option<&str>) -> Option<[u32; 3]> {
    if clock.contains(':') {
        parse_extended_clock_fields(clock, fraction)
    } else {
        parse_basic_clock_fields(clock, fraction)
    }
}

pub(super) fn parse_extended_clock_fields(clock: &str, fraction: Option<&str>) -> Option<[u32; 3]> {
    let parts = clock.split(':').collect::<Vec<_>>();
    match parts.as_slice() {
        [hour, minute] if fraction.is_none() => {
            Some([parse_two_digits(hour)?, parse_two_digits(minute)?, 0])
        }
        [hour, minute, second] => Some([
            parse_two_digits(hour)?,
            parse_two_digits(minute)?,
            parse_two_digits(second)?,
        ]),
        _ => None,
    }
}

pub(super) fn parse_basic_clock_fields(clock: &str, fraction: Option<&str>) -> Option<[u32; 3]> {
    let hour_end = ISO_TIME_FIELD_DIGITS;
    let minute_end = hour_end + ISO_TIME_FIELD_DIGITS;
    let second_end = minute_end + ISO_TIME_FIELD_DIGITS;
    let valid_length =
        clock.len() == hour_end || clock.len() == minute_end || clock.len() == second_end;
    if !quench_temporal::all_digits(clock)
        || !valid_length
        || fraction.is_some() && clock.len() != second_end
    {
        return None;
    }
    Some([
        clock.get(..hour_end)?.parse().ok()?,
        clock
            .get(hour_end..minute_end)
            .filter(|_| clock.len() >= minute_end)
            .and_then(|value| value.parse().ok())
            .unwrap_or(0),
        clock
            .get(minute_end..second_end)
            .filter(|_| clock.len() == second_end)
            .and_then(|value| value.parse().ok())
            .unwrap_or(0),
    ])
}
