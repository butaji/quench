//! Local time zone offsets of Date values, and the local fields and UTC or local date-times they map to.

use super::*;

/// The local fields of `milliseconds`, in the host's zone (`date_fields::date_parts_local`).
#[inline]
pub(super) fn date_parts_local(milliseconds: f64) -> Option<DateParts> {
    date_fields::date_parts_local(milliseconds, |timestamp| {
        date_offset_seconds(local_offset_cached(timestamp).unwrap_or_else(local_offset_now))
    })
}

#[inline]
pub(super) fn date_utc(milliseconds: f64) -> Option<DateTime<Utc>> {
    milliseconds
        .is_finite()
        .then(|| {
            Utc.timestamp_millis_opt(milliseconds.trunc() as i64)
                .single()
        })
        .flatten()
}

pub fn date_local(milliseconds: f64) -> Option<DateTime<FixedOffset>> {
    if !milliseconds.is_finite() || milliseconds.abs() > DATE_TIME_CLIP_LIMIT_MS {
        return None;
    }
    let timestamp = milliseconds.trunc() as i64;
    let offset_seconds = local_offset_cached(timestamp).unwrap_or_else(local_offset_now);
    let offset = FixedOffset::east_opt(date_offset_seconds(offset_seconds))?;
    Utc.timestamp_millis_opt(timestamp)
        .single()
        .map(|date| date.with_timezone(&offset))
}

/// `local_offset_at` through the span of timestamps it was last found constant over
/// (`local_zone::cached_offset`).
#[inline]
pub(super) fn local_offset_cached(timestamp: i64) -> Option<i32> {
    local_zone::cached_offset(timestamp, local_offset_at)
}

fn local_offset_at(timestamp: i64) -> Option<i32> {
    #[cfg(feature = "tzdb")]
    if let Some(zone) = local_timezone() {
        return zone
            .timestamp_millis_opt(timestamp)
            .single()
            .map(|date| date.offset().fix().local_minus_utc());
    }
    Local
        .timestamp_millis_opt(timestamp)
        .single()
        .map(|date| date.offset().fix().local_minus_utc())
}

pub(super) fn local_offset_now() -> i32 {
    #[cfg(feature = "tzdb")]
    if let Some(offset) = local_timezone()
        .and_then(|zone| {
            zone.timestamp_millis_opt(crate::clock::unix_millis() as i64)
                .single()
        })
        .map(|date| date.offset().fix().local_minus_utc())
    {
        return offset;
    }
    chrono::DateTime::<Utc>::from(crate::clock::system_now())
        .with_timezone(&Local)
        .offset()
        .fix()
        .local_minus_utc()
}

#[cfg(feature = "tzdb")]
#[inline]
pub(super) fn local_timezone_abbreviation(milliseconds: f64) -> Option<String> {
    let timestamp = milliseconds.trunc() as i64;
    let zone = local_timezone()?;
    let instant = Utc.timestamp_millis_opt(timestamp).single()?;
    zone.offset_from_utc_datetime(&instant.naive_utc())
        .abbreviation()
        .map(str::to_owned)
}

/// Without the time zone database, the C library names no zone (`chrono::Local` has no
/// abbreviation), so `Date.prototype.toString` omits the parenthesized name.
#[cfg(not(feature = "tzdb"))]
#[inline]
pub(super) fn local_timezone_abbreviation(milliseconds: f64) -> Option<String> {
    let _ = milliseconds;
    None
}
