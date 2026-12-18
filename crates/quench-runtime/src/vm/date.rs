use super::*;

mod legacy_parse;
mod local_zone;
mod numeric_parse;
mod setter_spec;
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
const DATE_PROTOTYPE_ALIASES: &[(Atom, Atom)] = &[(crate::vm::static_atoms::static_atom!("toGMTString"), crate::vm::static_atoms::static_atom!("toUTCString"))];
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
use numeric_parse::parse_numeric_date_parts;
use parsing::{parse_date_digits, parse_date_fraction, parse_date_string};
use setter_spec::DateSetter;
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
const DATE_OFFSET_FIELD_WIDTH: usize = 2;
const DATE_MINUTES_PER_HOUR: u32 = 60;
const ISO_YEAR_MAX: i64 = 9_999;
const ISO_EXTENDED_YEAR_WIDTH: usize = 6;
const DATE_WEEKDAYS: [&str; 7] = crate::units::WEEKDAY_ABBREVIATIONS;
const DATE_MONTHS: [&str; 12] = crate::units::MONTH_ABBREVIATIONS;
const DEFAULT_DATE_COMPONENTS: [f64; DATE_COMPONENT_COUNT] =
    [0.0, 0.0, FIRST_DAY_OF_MONTH, 0.0, 0.0, 0.0, 0.0];

/// The date component a getter reads from its decomposition.
#[derive(Clone, Copy)]
enum DateField {
    Year,
    LegacyYear,
    Month,
    Day,
    Weekday,
    Hour,
    Minute,
    Second,
    Millisecond,
}

/// Each getter's decomposition (`true` for UTC) and the field it reads.
const DATE_GETTERS: &[(Native, bool, DateField)] = &[
    (Native::DateGetFullYear, false, DateField::Year),
    (Native::DateGetUTCFullYear, true, DateField::Year),
    (Native::DateGetMonth, false, DateField::Month),
    (Native::DateGetUTCMonth, true, DateField::Month),
    (Native::DateGetDate, false, DateField::Day),
    (Native::DateGetUTCDate, true, DateField::Day),
    (Native::DateGetDay, false, DateField::Weekday),
    (Native::DateGetUTCDay, true, DateField::Weekday),
    (Native::DateGetHours, false, DateField::Hour),
    (Native::DateGetUTCHours, true, DateField::Hour),
    (Native::DateGetMinutes, false, DateField::Minute),
    (Native::DateGetUTCMinutes, true, DateField::Minute),
    (Native::DateGetSeconds, false, DateField::Second),
    (Native::DateGetUTCSeconds, true, DateField::Second),
    (Native::DateGetMilliseconds, false, DateField::Millisecond),
    (Native::DateGetUTCMilliseconds, true, DateField::Millisecond),
    (Native::DateGetYear, false, DateField::LegacyYear),
];

fn date_getter(native: Native, milliseconds: f64) -> Option<f64> {
    if !date_reads(native) {
        return None;
    }
    if matches!(native, Native::DateGetTime | Native::DateValueOf) {
        return Some(milliseconds);
    }
    if native == Native::DateGetTimezoneOffset {
        return Some(timezone_offset_minutes(milliseconds));
    }
    let (utc, field) = DATE_GETTERS
        .iter()
        .find(|(candidate, _, _)| *candidate == native)
        .map(|&(_, utc, field)| (utc, field))?;
    let parts = if utc {
        date_parts_utc(milliseconds)
    } else {
        date_parts_local(milliseconds)
    };
    let Some(parts) = parts else {
        return Some(f64::NAN);
    };
    Some(field_value(field, &parts))
}

fn timezone_offset_minutes(milliseconds: f64) -> f64 {
    let offset = milliseconds
        .is_finite()
        .then(|| local_offset_cached(milliseconds.trunc() as i64))
        .flatten()
        .map(|offset| -offset / SECONDS_PER_MINUTE);
    offset.map_or(f64::NAN, f64::from)
}

fn field_value(field: DateField, parts: &DateParts) -> f64 {
    match field {
        DateField::Year => f64::from(parts.year),
        DateField::LegacyYear => f64::from(parts.year - LEGACY_DATE_YEAR_OFFSET),
        DateField::Month => f64::from(parts.month),
        DateField::Day => f64::from(parts.day),
        DateField::Weekday => f64::from(parts.weekday),
        DateField::Hour => f64::from(parts.hour),
        DateField::Minute => f64::from(parts.minute),
        DateField::Second => f64::from(parts.second),
        DateField::Millisecond => f64::from(parts.millisecond),
    }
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

fn make_date_milliseconds(components: [f64; DATE_COMPONENT_COUNT], utc: bool) -> f64 {
    if components.iter().any(|component| !component.is_finite()) {
        return f64::NAN;
    }
    let [year, month, day, hour, minute, second, millisecond] = components.map(f64::trunc);
    let normalized_year = year + (month / MONTHS_PER_YEAR).floor();
    if normalized_year < f64::from(i32::MIN) || normalized_year > f64::from(i32::MAX) {
        return f64::NAN;
    }
    let year = normalized_year as i32;
    let month = month.rem_euclid(MONTHS_PER_YEAR) as u32 + 1;
    let day_ms = days_from_civil(f64::from(year), f64::from(month), 1.0) * MILLISECONDS_PER_DAY
        + (day - 1.0) * MILLISECONDS_PER_DAY;
    let wall_ms = ((hour * MILLISECONDS_PER_HOUR + minute * MILLISECONDS_PER_MINUTE)
        + second * MILLISECONDS_PER_SECOND)
        + millisecond;
    if utc {
        return time_clip(day_ms + wall_ms);
    }
    local_date_milliseconds(year, month, day, day_ms, wall_ms)
}

/// A wall-clock time in the local zone, resolved to its instant.
fn local_date_milliseconds(year: i32, month: u32, day: f64, day_ms: f64, wall_ms: f64) -> f64 {
    let Some(date) = NaiveDate::from_ymd_opt(year, month, 1) else {
        return local_fallback(day_ms, wall_ms);
    };
    let Some(day_offset) = finite_i64(day - 1.0) else {
        return f64::NAN;
    };
    let Some(time_ms) = finite_i64(wall_ms.trunc()) else {
        return f64::NAN;
    };
    let Some(date_time) = date
        .and_hms_opt(0, 0, 0)
        .and_then(|midnight| midnight.checked_add_signed(Duration::days(day_offset)))
        .and_then(|day| day.checked_add_signed(Duration::milliseconds(time_ms)))
    else {
        return local_fallback(day_ms, wall_ms);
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

fn local_fallback(day_ms: f64, wall_ms: f64) -> f64 {
    let offset = date_offset_seconds(local_offset_now());
    time_clip(day_ms + wall_ms - f64::from(offset) * MILLISECONDS_PER_SECOND)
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
