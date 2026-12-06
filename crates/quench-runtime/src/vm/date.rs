use super::*;

mod legacy_parse;
mod local_zone;
use crate::host::{CapabilityId, HostContext};
use chrono::{
    DateTime, Datelike, Duration, FixedOffset, Local, NaiveDate, NaiveDateTime, Offset, TimeZone,
    Timelike, Utc,
};
#[cfg(feature = "tzdb")]
use chrono_tz::OffsetName;
#[cfg(feature = "tzdb")]
use local_zone::local_timezone;
pub use local_zone::local_timezone_changed;

/// The `Date.prototype` aliases the rows do not hold: each names a row's function under another name.
const DATE_PROTOTYPE_ALIASES: &[(&str, &str)] = &[("toGMTString", "toUTCString")];
use crate::units::SECONDS_PER_MINUTE;
const LEGACY_DATE_YEAR_OFFSET: i32 = 1900;
const MONTHS_PER_YEAR: f64 = 12.0;
use crate::units::MILLISECONDS_PER_SECOND;
const MILLISECONDS_PER_MINUTE: f64 = 60_000.0;
const MILLISECONDS_PER_HOUR: f64 = 3_600_000.0;
const HOURS_PER_DAY: f64 = 24.0;
/// Nanoseconds per millisecond, the factor from a time value to a `Temporal.Instant` epoch.
const INSTANT_NANOSECONDS_PER_MILLISECOND: i128 = 1_000_000;
const MILLISECONDS_PER_DAY: f64 = MILLISECONDS_PER_HOUR * HOURS_PER_DAY;
pub use crate::staged::date_fields::DATE_TIME_CLIP_LIMIT_MS;
use crate::staged::date_fields::{self, DateParts, date_parts_utc, days_from_civil};

mod constructors;
mod conversions;
mod formatting;
mod installation;
mod local_offsets;
mod parsing;
mod prototype_getters;
mod setters;
mod time_values;
use formatting::{
    format_date_date_string, format_date_iso, format_date_string, format_date_time_string,
};
pub use local_offsets::date_local;
use local_offsets::{
    date_parts_local, date_utc, local_offset_cached, local_offset_now, local_timezone_abbreviation,
};
use parsing::{parse_date_digits, parse_date_fraction, parse_date_string};
pub use time_values::date_reads;
use time_values::date_utc_constructor_value;
const LEGACY_DATE_YEAR_MIN: f64 = 0.0;
const LEGACY_DATE_YEAR_MAX: f64 = 99.0;
const LEGACY_DATE_YEAR_MAX_INT: i32 = 99;
pub(super) const DATE_COMPONENT_COUNT: usize = 7;
const YEAR_COMPONENT: usize = 0;
const MONTH_COMPONENT: usize = 1;
const DAY_COMPONENT: usize = 2;
const HOUR_COMPONENT: usize = 3;
const MINUTE_COMPONENT: usize = 4;
const SECOND_COMPONENT: usize = 5;
const MILLISECOND_COMPONENT: usize = 6;
const REQUIRED_DATE_SETTER_ARGUMENTS: usize = 1;
const EPOCH_MILLISECONDS: f64 = 0.0;
const DATE_LOCAL_DISAMBIGUATION: &str = "compatible";
const DATE_CONSTRUCTOR_MULTI_ARGUMENT_THRESHOLD: usize = 2;
pub(super) const DATE_SETTER_YEAR_ARGUMENT_LIMIT: usize = 3;
pub(super) const DATE_SETTER_MONTH_ARGUMENT_LIMIT: usize = 2;
pub(super) const DATE_SETTER_DAY_ARGUMENT_LIMIT: usize = 1;
pub(super) const DATE_SETTER_HOUR_ARGUMENT_LIMIT: usize = 4;
pub(super) const DATE_SETTER_MINUTE_ARGUMENT_LIMIT: usize = 3;
pub(super) const DATE_SETTER_SECOND_ARGUMENT_LIMIT: usize = 2;
pub(super) const DATE_SETTER_MILLISECOND_ARGUMENT_LIMIT: usize = 1;
const FIRST_DAY_OF_MONTH: f64 = 1.0;
const DATE_DAY_FIELD_WIDTH: usize = 2;
const DATE_TIME_FIELD_WIDTH: usize = 2;
const DATE_YEAR_MINIMUM_WIDTH: usize = 4;
const DATE_EXPANDED_YEAR_DIGITS: usize = 6;
const DATE_MAX_DAY_OF_MONTH: f64 = 31.0;
const DATE_FRACTION_RADIX: f64 = 10.0;
const DATE_DEFAULT_SECONDS_TEXT: &str = "00";
const DATE_DEFAULT_MONTH_DAY_TEXT: &str = "01";
const DATE_NEGATIVE_ZERO_YEAR_TEXT: &str = "-000000";
const DATE_MILLISECOND_DIGITS: usize = 3;
const DATE_OFFSET_FIELD_WIDTH: usize = 2;
const DATE_MINUTES_PER_HOUR: u32 = 60;
const ISO_YEAR_MAX: i64 = 9_999;
const ISO_EXTENDED_YEAR_WIDTH: usize = 6;
const DATE_WEEKDAYS: [&str; 7] = crate::units::WEEKDAY_ABBREVIATIONS;
const DATE_MONTHS: [&str; 12] = crate::units::MONTH_ABBREVIATIONS;
const DEFAULT_DATE_COMPONENTS: [f64; DATE_COMPONENT_COUNT] =
    [0.0, 0.0, FIRST_DAY_OF_MONTH, 0.0, 0.0, 0.0, 0.0];

fn date_getter(native: Native, milliseconds: f64) -> Option<f64> {
    if !date_reads(native) {
        return None;
    }
    if native == Native::DateGetTime || native == Native::DateValueOf {
        return Some(milliseconds);
    }
    if native == Native::DateGetTimezoneOffset {
        let offset = milliseconds
            .is_finite()
            .then(|| local_offset_cached(milliseconds.trunc() as i64))
            .flatten()
            .map(|offset| -offset / SECONDS_PER_MINUTE);
        return Some(offset.map_or(f64::NAN, f64::from));
    }
    let utc = matches!(
        native,
        Native::DateGetUTCFullYear
            | Native::DateGetUTCMonth
            | Native::DateGetUTCDate
            | Native::DateGetUTCDay
            | Native::DateGetUTCHours
            | Native::DateGetUTCMinutes
            | Native::DateGetUTCSeconds
            | Native::DateGetUTCMilliseconds
    );
    let parts = if utc {
        date_parts_utc(milliseconds)
    } else {
        date_parts_local(milliseconds)
    };
    let Some(parts) = parts else {
        return Some(f64::NAN);
    };
    Some(match native {
        Native::DateGetFullYear | Native::DateGetUTCFullYear => f64::from(parts.year),
        Native::DateGetMonth | Native::DateGetUTCMonth => f64::from(parts.month),
        Native::DateGetDate | Native::DateGetUTCDate => f64::from(parts.day),
        Native::DateGetDay | Native::DateGetUTCDay => f64::from(parts.weekday),
        Native::DateGetHours | Native::DateGetUTCHours => f64::from(parts.hour),
        Native::DateGetMinutes | Native::DateGetUTCMinutes => f64::from(parts.minute),
        Native::DateGetSeconds | Native::DateGetUTCSeconds => f64::from(parts.second),
        Native::DateGetMilliseconds | Native::DateGetUTCMilliseconds => {
            f64::from(parts.millisecond)
        }
        Native::DateGetYear => f64::from(parts.year - LEGACY_DATE_YEAR_OFFSET),
        _ => return None,
    })
}

fn resolve_local_date_time(date_time: NaiveDateTime) -> Option<DateTime<Utc>> {
    #[cfg(feature = "tzdb")]
    if let Some(zone) = local_timezone() {
        return super::local_time::resolve_local_datetime(
            date_time,
            &zone,
            DATE_LOCAL_DISAMBIGUATION,
        );
    }
    super::local_time::resolve_local_datetime(date_time, &Local, DATE_LOCAL_DISAMBIGUATION)
}

struct DateSetter {
    utc: bool,
    start_component: usize,
    required_arguments: usize,
    maximum_arguments: usize,
    recovers_invalid_date: bool,
    legacy_year: bool,
}

impl DateSetter {
    const fn from_native(native: Native) -> Option<Self> {
        let (utc, start_component, maximum_arguments, recovers_invalid_date, legacy_year) =
            match native {
                Native::DateSetFullYear => (
                    false,
                    YEAR_COMPONENT,
                    DATE_SETTER_YEAR_ARGUMENT_LIMIT,
                    true,
                    false,
                ),
                Native::DateSetUTCFullYear => (
                    true,
                    YEAR_COMPONENT,
                    DATE_SETTER_YEAR_ARGUMENT_LIMIT,
                    true,
                    false,
                ),
                Native::DateSetYear => (
                    false,
                    YEAR_COMPONENT,
                    DATE_SETTER_DAY_ARGUMENT_LIMIT,
                    true,
                    true,
                ),
                Native::DateSetMonth => (
                    false,
                    MONTH_COMPONENT,
                    DATE_SETTER_MONTH_ARGUMENT_LIMIT,
                    false,
                    false,
                ),
                Native::DateSetUTCMonth => (
                    true,
                    MONTH_COMPONENT,
                    DATE_SETTER_MONTH_ARGUMENT_LIMIT,
                    false,
                    false,
                ),
                Native::DateSetDate => (
                    false,
                    DAY_COMPONENT,
                    DATE_SETTER_DAY_ARGUMENT_LIMIT,
                    false,
                    false,
                ),
                Native::DateSetUTCDate => (
                    true,
                    DAY_COMPONENT,
                    DATE_SETTER_DAY_ARGUMENT_LIMIT,
                    false,
                    false,
                ),
                Native::DateSetHours => (
                    false,
                    HOUR_COMPONENT,
                    DATE_SETTER_HOUR_ARGUMENT_LIMIT,
                    false,
                    false,
                ),
                Native::DateSetUTCHours => (
                    true,
                    HOUR_COMPONENT,
                    DATE_SETTER_HOUR_ARGUMENT_LIMIT,
                    false,
                    false,
                ),
                Native::DateSetMinutes => (
                    false,
                    MINUTE_COMPONENT,
                    DATE_SETTER_MINUTE_ARGUMENT_LIMIT,
                    false,
                    false,
                ),
                Native::DateSetUTCMinutes => (
                    true,
                    MINUTE_COMPONENT,
                    DATE_SETTER_MINUTE_ARGUMENT_LIMIT,
                    false,
                    false,
                ),
                Native::DateSetSeconds => (
                    false,
                    SECOND_COMPONENT,
                    DATE_SETTER_SECOND_ARGUMENT_LIMIT,
                    false,
                    false,
                ),
                Native::DateSetUTCSeconds => (
                    true,
                    SECOND_COMPONENT,
                    DATE_SETTER_SECOND_ARGUMENT_LIMIT,
                    false,
                    false,
                ),
                Native::DateSetMilliseconds => (
                    false,
                    MILLISECOND_COMPONENT,
                    DATE_SETTER_MILLISECOND_ARGUMENT_LIMIT,
                    false,
                    false,
                ),
                Native::DateSetUTCMilliseconds => (
                    true,
                    MILLISECOND_COMPONENT,
                    DATE_SETTER_MILLISECOND_ARGUMENT_LIMIT,
                    false,
                    false,
                ),
                _ => return None,
            };
        Some(Self {
            utc,
            start_component,
            required_arguments: REQUIRED_DATE_SETTER_ARGUMENTS,
            maximum_arguments,
            recovers_invalid_date,
            legacy_year,
        })
    }
}

fn make_date_milliseconds(components: [f64; DATE_COMPONENT_COUNT], utc: bool) -> f64 {
    if components.iter().any(|component| !component.is_finite()) {
        return f64::NAN;
    }
    let [year, month, day, hour, minute, second, millisecond] = components;
    let year = year.trunc();
    let month = month.trunc();
    let day = day.trunc();
    let hour = hour.trunc();
    let minute = minute.trunc();
    let second = second.trunc();
    let millisecond = millisecond.trunc();
    let normalized_year = year + (month / MONTHS_PER_YEAR).floor();
    if normalized_year < f64::from(i32::MIN) || normalized_year > f64::from(i32::MAX) {
        return f64::NAN;
    }
    let year = normalized_year as i32;
    let month = month.rem_euclid(MONTHS_PER_YEAR) as u32 + 1;
    if utc {
        let day_ms = days_from_civil(f64::from(year), f64::from(month), 1.0) * MILLISECONDS_PER_DAY
            + (day - 1.0) * MILLISECONDS_PER_DAY;
        let time_ms = ((hour * MILLISECONDS_PER_HOUR + minute * MILLISECONDS_PER_MINUTE)
            + second * MILLISECONDS_PER_SECOND)
            + millisecond;
        return time_clip(day_ms + time_ms);
    }
    let day_ms = days_from_civil(f64::from(year), f64::from(month), 1.0) * MILLISECONDS_PER_DAY
        + (day - 1.0) * MILLISECONDS_PER_DAY;
    let local_wall_time_ms = ((hour * MILLISECONDS_PER_HOUR + minute * MILLISECONDS_PER_MINUTE)
        + second * MILLISECONDS_PER_SECOND)
        + millisecond;
    let Some(date) = NaiveDate::from_ymd_opt(year, month, 1) else {
        let offset = date_offset_seconds(local_offset_now());
        return time_clip(
            day_ms + local_wall_time_ms - f64::from(offset) * MILLISECONDS_PER_SECOND,
        );
    };
    let Some(day_offset) = finite_i64(day - 1.0) else {
        return f64::NAN;
    };
    let time_ms = hour * MILLISECONDS_PER_HOUR
        + minute * MILLISECONDS_PER_MINUTE
        + second * MILLISECONDS_PER_SECOND
        + millisecond;
    let Some(time_ms) = finite_i64(time_ms.trunc()) else {
        return f64::NAN;
    };
    let Some(date_time) = date
        .and_hms_opt(0, 0, 0)
        .and_then(|midnight| midnight.checked_add_signed(Duration::days(day_offset)))
        .and_then(|day| day.checked_add_signed(Duration::milliseconds(time_ms)))
    else {
        let offset = date_offset_seconds(local_offset_now());
        return time_clip(
            day_ms + local_wall_time_ms - f64::from(offset) * MILLISECONDS_PER_SECOND,
        );
    };
    let Some(instant) = resolve_local_date_time(date_time) else {
        return f64::NAN;
    };
    let wall_milliseconds = date_time.and_utc().timestamp_millis();
    let offset_seconds =
        (wall_milliseconds - instant.timestamp_millis()) / MILLISECONDS_PER_SECOND as i64;
    time_clip(
        wall_milliseconds as f64
            - f64::from(date_offset_seconds(offset_seconds as i32)) * MILLISECONDS_PER_SECOND,
    )
}

// Retain Date's existing minute precision independently of transition disambiguation.
fn date_offset_seconds(offset_seconds: i32) -> i32 {
    offset_seconds / SECONDS_PER_MINUTE * SECONDS_PER_MINUTE
}

fn finite_i64(value: f64) -> Option<i64> {
    (value.is_finite() && value.abs() <= DATE_TIME_CLIP_LIMIT_MS).then_some(value as i64)
}

pub(super) fn time_clip(value: f64) -> f64 {
    if value.is_finite() && value.abs() <= DATE_TIME_CLIP_LIMIT_MS {
        let clipped = value.trunc();
        if clipped == 0.0 {
            EPOCH_MILLISECONDS
        } else {
            clipped
        }
    } else {
        f64::NAN
    }
}

fn parse_numeric_date_parts(date: &str, time: Option<&str>, strict: bool) -> Option<f64> {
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
    let date_tail = date.get(year_width..)?;
    let (month_text, day_text) = if date_tail.is_empty() {
        (DATE_DEFAULT_MONTH_DAY_TEXT, DATE_DEFAULT_MONTH_DAY_TEXT)
    } else {
        let date_tail = date_tail.strip_prefix('-')?;
        date_tail
            .split_once('-')
            .unwrap_or((date_tail, DATE_DEFAULT_MONTH_DAY_TEXT))
    };
    let month = parse_date_digits(month_text, DATE_DAY_FIELD_WIDTH, strict)?;
    let day = parse_date_digits(day_text, DATE_DAY_FIELD_WIDTH, strict)?;
    if !(1.0..=MONTHS_PER_YEAR).contains(&month)
        || !(FIRST_DAY_OF_MONTH..=DATE_MAX_DAY_OF_MONTH).contains(&day)
    {
        return None;
    }
    let Some(time) = time else {
        let utc =
            month_text.len() == DATE_DAY_FIELD_WIDTH && day_text.len() == DATE_DAY_FIELD_WIDTH;
        return Some(make_date_milliseconds(
            [f64::from(year), month - 1.0, day, 0.0, 0.0, 0.0, 0.0],
            utc,
        ));
    };
    let (time, offset_minutes) = if let Some(time) = time.strip_suffix(['Z', 'z']) {
        (time, Some(0.0))
    } else if let Some(index) = time.rfind(['+', '-']) {
        let (clock, offset) = time.split_at(index);
        (clock, Some(parse_date_offset(offset, strict)?))
    } else {
        (time, None)
    };
    let (hour, rest) = time.split_once(':')?;
    let (minute, rest) = rest
        .split_once(':')
        .unwrap_or((rest, DATE_DEFAULT_SECONDS_TEXT));
    let (second, fraction) = rest.split_once('.').unwrap_or((rest, "0"));
    let hour = parse_date_digits(hour, DATE_TIME_FIELD_WIDTH, strict)?;
    let minute = parse_date_digits(minute, DATE_TIME_FIELD_WIDTH, strict)?;
    let second = parse_date_digits(second, DATE_TIME_FIELD_WIDTH, strict)?;
    let millisecond = parse_date_fraction(fraction)?;
    if hour > HOURS_PER_DAY
        || minute >= f64::from(DATE_MINUTES_PER_HOUR)
        || second >= f64::from(SECONDS_PER_MINUTE)
        || (hour == HOURS_PER_DAY
            && (minute != 0.0
                || second != 0.0
                || millisecond != 0.0
                || (strict && fraction.bytes().any(|byte| byte != b'0'))))
    {
        return None;
    }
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

fn parse_date_offset(text: &str, strict: bool) -> Option<f64> {
    let sign = if text.starts_with('-') { -1.0 } else { 1.0 };
    let digits = text.get(1..)?;
    if !digits
        .bytes()
        .all(|byte| byte.is_ascii_digit() || byte == b':')
    {
        return None;
    }
    let (hour, minute) = if let Some((hour, minute)) = digits.split_once(':') {
        (
            parse_date_digits(hour, DATE_OFFSET_FIELD_WIDTH, strict)?,
            parse_date_digits(minute, DATE_OFFSET_FIELD_WIDTH, strict)?,
        )
    } else if digits.len() == DATE_OFFSET_FIELD_WIDTH * 2
        || (!strict
            && digits.len() > DATE_OFFSET_FIELD_WIDTH
            && digits.len() < DATE_OFFSET_FIELD_WIDTH * 2)
    {
        let hour_width = digits.len() - DATE_OFFSET_FIELD_WIDTH;
        (
            parse_date_digits(&digits[..hour_width], DATE_OFFSET_FIELD_WIDTH, strict)?,
            parse_date_digits(&digits[hour_width..], DATE_OFFSET_FIELD_WIDTH, true)?,
        )
    } else if !strict {
        (
            parse_date_digits(digits, DATE_OFFSET_FIELD_WIDTH, false)?,
            0.0,
        )
    } else {
        return None;
    };
    if strict && (hour >= HOURS_PER_DAY || minute >= f64::from(DATE_MINUTES_PER_HOUR)) {
        return None;
    }
    Some(sign * (hour * f64::from(DATE_MINUTES_PER_HOUR) + minute))
}
