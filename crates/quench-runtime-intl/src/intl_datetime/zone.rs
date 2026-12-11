use super::*;
use crate::intl_datetime_parts::DateTimeFields;
use chrono::{FixedOffset, NaiveDate, Offset, TimeZone, Utc};
use quench_runtime::units::SECONDS_PER_MINUTE;
use std::str::FromStr;

/// The display name of a time zone in `style`, for the given local date and time.
pub(crate) fn time_zone_name_for(style: &str, zone: &str, fields: &DateTimeFields) -> String {
    let zone = quench_temporal::timezone_primary_name(zone);
    if zone.eq_ignore_ascii_case("utc") {
        return match style {
            "long" | "longGeneric" => "Coordinated Universal Time".into(),
            _ => "UTC".into(),
        };
    }
    if let Some(name) = offset_time_zone_name(style, zone) {
        return name;
    }
    if let Some(name) = time_zone_name_from_zone(style, zone, fields) {
        return name;
    }
    match style {
        "long" | "longGeneric" if zone == DEFAULT_TIME_ZONE => {
            DEFAULT_TIME_ZONE_LONG_NAME.to_string()
        }
        "long" | "longGeneric" => zone.to_string(),
        "longOffset" => DEFAULT_TIME_ZONE_LONG_OFFSET.to_string(),
        _ if zone == DEFAULT_TIME_ZONE => DEFAULT_TIME_ZONE_SHORT_NAME.to_string(),
        _ => zone.to_string(),
    }
}

fn offset_time_zone_name(style: &str, zone: &str) -> Option<String> {
    let offset = FixedOffset::from_str(zone).ok()?.local_minus_utc();
    if offset == 0 {
        return Some("GMT".into());
    }
    let (sign, hours, minutes) = split_offset(offset);
    Some(if style == "longOffset" {
        format!("GMT{sign}{hours:02}:{minutes:02}")
    } else if minutes == 0 {
        format!("GMT{sign}{hours}")
    } else {
        format!("GMT{sign}{hours}:{minutes:02}")
    })
}

/// The sign, hours and minutes of a UTC offset given in seconds.
fn split_offset(offset: i32) -> (char, i32, i32) {
    let sign = if offset < 0 { '-' } else { '+' };
    let absolute_offset = offset.abs();
    (
        sign,
        absolute_offset / SECONDS_PER_HOUR as i32,
        absolute_offset % SECONDS_PER_HOUR as i32 / SECONDS_PER_MINUTE,
    )
}

fn time_zone_name_from_zone(style: &str, zone: &str, fields: &DateTimeFields) -> Option<String> {
    let zone = chrono_tz::Tz::from_str(zone).ok()?;
    let date = NaiveDate::from_ymd_opt(fields.year, fields.month, fields.day)?;
    let local = date.and_hms_opt(fields.hour, fields.minute, fields.second)?;
    let zoned = zone
        .from_local_datetime(&local)
        .earliest()
        .or_else(|| zone.from_local_datetime(&local).latest())?;
    let abbreviation = zoned.format("%Z").to_string();
    if matches!(style, "long" | "longGeneric") {
        return Some(long_zone_name(&abbreviation, &zone));
    }
    if matches!(style, "shortOffset" | "longOffset") {
        return Some(offset_zone_name(
            style,
            zoned.offset().fix().local_minus_utc(),
        ));
    }
    Some(abbreviation)
}

/// The long English name of a zone's abbreviation, or the zone itself when it has none.
fn long_zone_name(abbreviation: &str, zone: &chrono_tz::Tz) -> String {
    match abbreviation {
        "CET" => "Central European Standard Time".into(),
        "CEST" => "Central European Summer Time".into(),
        "EST" => "Eastern Standard Time".into(),
        "EDT" => "Eastern Daylight Time".into(),
        "PST" => "Pacific Standard Time".into(),
        "PDT" => "Pacific Daylight Time".into(),
        _ => zone.to_string(),
    }
}

fn offset_zone_name(style: &str, offset: i32) -> String {
    let (sign, hours, minutes) = split_offset(offset);
    if style == "longOffset" || minutes != 0 {
        format!("GMT{sign}{hours:02}:{minutes:02}")
    } else {
        format!("GMT{sign}{hours}")
    }
}

pub(crate) fn normalize_time_zone_identifier(zone: &str) -> Option<String> {
    if zone.eq_ignore_ascii_case("utc") {
        return Some("UTC".into());
    }
    if let Some(minutes) = time_zone_offset_minutes(zone) {
        if minutes == 0 {
            return Some("+00:00".into());
        }
        let sign = if minutes.is_negative() { '-' } else { '+' };
        let total_minutes = minutes.abs();
        return Some(format!(
            "{sign}{:02}:{:02}",
            total_minutes / MINUTES_PER_HOUR,
            total_minutes % MINUTES_PER_HOUR
        ));
    }
    quench_intl::time_zone_identifier(zone).map(str::to_owned)
}

pub(crate) fn date_in_time_zone(
    milliseconds: f64,
    zone: Option<&str>,
) -> Option<chrono::DateTime<chrono::FixedOffset>> {
    let Some(zone) = zone else {
        return quench_runtime::vm::date::date_local(milliseconds);
    };
    if let Some(minutes) = time_zone_offset_minutes(zone) {
        let seconds = minutes.checked_mul(SECONDS_PER_MINUTE)?;
        let offset = FixedOffset::east_opt(seconds)?;
        return Utc
            .timestamp_millis_opt(milliseconds.trunc() as i64)
            .single()
            .map(|instant| instant.with_timezone(&offset));
    }
    let timezone = chrono_tz::Tz::from_str(zone).ok().or_else(|| {
        normalize_time_zone_identifier(zone)
            .and_then(|canonical| chrono_tz::Tz::from_str(&canonical).ok())
    })?;
    Utc.timestamp_millis_opt(milliseconds.trunc() as i64)
        .single()
        .map(|instant| instant.with_timezone(&timezone).fixed_offset())
}

pub(crate) fn date_time_fields_at_time_clip(
    milliseconds: f64,
    zone: Option<&str>,
) -> Option<DateTimeFields> {
    let offset_minutes = match zone {
        None => DEFAULT_TIME_ZONE_OFFSET_MINUTES,
        Some(zone) if zone.eq_ignore_ascii_case("utc") => 0,
        Some(zone) => time_zone_offset_minutes(zone)?,
    };
    let offset_milliseconds = i64::from(offset_minutes)
        .checked_mul(i64::from(SECONDS_PER_MINUTE))?
        .checked_mul(MILLISECONDS_PER_SECOND)?;
    let local_milliseconds = (milliseconds.trunc() as i64).checked_add(offset_milliseconds)?;
    let days = local_milliseconds.div_euclid(MILLISECONDS_PER_DAY);
    let within_day = local_milliseconds.rem_euclid(MILLISECONDS_PER_DAY);
    let date: crate::temporal_date::IsoDate = quench_temporal::civil_from_days(days)?.into();
    let hour = within_day / MILLISECONDS_PER_HOUR;
    let within_hour = within_day % MILLISECONDS_PER_HOUR;
    let minute = within_hour / (i64::from(SECONDS_PER_MINUTE) * MILLISECONDS_PER_SECOND);
    let within_minute = within_hour % (i64::from(SECONDS_PER_MINUTE) * MILLISECONDS_PER_SECOND);
    Some(DateTimeFields::from_components(
        date.year,
        date.month,
        date.day,
        u32::try_from(hour).ok()?,
        u32::try_from(minute).ok()?,
        u32::try_from(within_minute / MILLISECONDS_PER_SECOND).ok()?,
        u32::try_from(within_minute % MILLISECONDS_PER_SECOND).ok()?,
    ))
}

pub(crate) fn time_zone_offset_minutes(zone: &str) -> Option<i32> {
    let sign = quench_temporal::offset_sign(zone)?;
    let digits = &zone[TIME_ZONE_SIGN_LENGTH..];
    let (hours, minutes) = match digits.len() {
        TIME_ZONE_HOUR_DIGITS => (digits, "00"),
        TIME_ZONE_COMPACT_DIGITS => (
            &digits[..TIME_ZONE_HOUR_DIGITS],
            &digits[TIME_ZONE_HOUR_DIGITS..],
        ),
        TIME_ZONE_COLON_DIGITS => {
            if digits.as_bytes().get(TIME_ZONE_HOUR_DIGITS) != Some(&b':') {
                return None;
            }
            (
                &digits[..TIME_ZONE_HOUR_DIGITS],
                &digits[TIME_ZONE_HOUR_DIGITS + 1..],
            )
        }
        _ => return None,
    };
    if !hours.bytes().all(|byte| byte.is_ascii_digit())
        || !minutes.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    let hours = hours.parse::<i32>().ok()?;
    let minutes = minutes.parse::<i32>().ok()?;
    if hours > MAX_TIME_ZONE_HOUR || minutes > MAX_TIME_ZONE_MINUTE {
        return None;
    }
    Some(sign * (hours * MINUTES_PER_HOUR + minutes))
}
