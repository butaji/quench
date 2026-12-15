use super::*;
use crate::temporal_difference_options::DEFAULT_ROUND_MODE;

/// The divisor that halves a transition search bracket.
const BISECTION_DIVISOR: i128 = 2;

pub(crate) fn timezone_offset_nanoseconds(zone: &str, epoch: i128) -> Option<i128> {
    if let Some(offset) = fixed_time_zone_offset_nanoseconds(zone) {
        return Some(offset);
    }
    let seconds = i64::try_from(epoch.div_euclid(NANOSECONDS_PER_SECOND)).ok()?;
    let nanos = epoch.rem_euclid(NANOSECONDS_PER_SECOND) as u32;
    let utc = Utc.timestamp_opt(seconds, nanos).single()?;
    let offset = zone
        .parse::<chrono_tz::Tz>()
        .ok()?
        .offset_from_utc_datetime(&utc.naive_utc())
        .fix()
        .local_minus_utc();
    Some(i128::from(offset) * NANOSECONDS_PER_SECOND)
}

pub(super) fn fixed_time_zone_offset_nanoseconds(zone: &str) -> Option<i128> {
    if ZERO_OFFSET_TIME_ZONES.contains(&zone) {
        return Some(0);
    }
    parse_offset_nanoseconds(zone)
}

pub(super) fn zoned_time_zones_equivalent(left: &str, right: &str) -> bool {
    if left == right {
        return true;
    }
    match (
        parse_offset_nanoseconds(left),
        parse_offset_nanoseconds(right),
    ) {
        (Some(left), Some(right)) => left == right,
        (Some(_), None) | (None, Some(_)) => false,
        (None, None) => {
            quench_temporal::timezone_primary_name(left)
                == quench_temporal::timezone_primary_name(right)
        }
    }
}

pub(crate) fn time_zone_display_offset(time_zone: &str, offset: i128) -> i128 {
    if fixed_time_zone_offset_nanoseconds(time_zone).is_some() {
        offset
    } else {
        quench_temporal::round_temporal_nanoseconds(offset, NANOSECONDS_PER_MINUTE, DEFAULT_ROUND_MODE)
            * NANOSECONDS_PER_MINUTE
    }
}

pub(super) fn canonical_time_zone(value: &str) -> Option<String> {
    if value.eq_ignore_ascii_case("utc") {
        return Some("UTC".into());
    }
    if value.starts_with(['+', '-']) {
        if !valid_time_zone_offset(value) {
            return None;
        }
        let seconds = quench_temporal::offset_seconds(value);
        let sign = if seconds < 0 { '-' } else { '+' };
        let seconds = seconds.unsigned_abs();
        let hours = seconds / SECONDS_PER_HOUR as u32;
        let minutes = seconds / SECONDS_PER_MINUTE as u32 % SECONDS_PER_MINUTE as u32;
        return Some(format!("{sign}{hours:02}:{minutes:02}"));
    }
    chrono_tz::TZ_VARIANTS
        .iter()
        .find(|time_zone| time_zone.name().eq_ignore_ascii_case(value))
        .map(|time_zone| time_zone.name().to_owned())
}

pub(super) fn valid_time_zone_offset(value: &str) -> bool {
    quench_temporal::valid_timezone_offset(value)
}

pub(super) fn time_zone_from_datetime_identifier(value: &str) -> Option<String> {
    let (base, has_annotations) = value
        .split_once('[')
        .map_or((value, false), |(base, _)| (base, true));
    if has_annotations {
        return parse_zoned_date_time_string(value).map(|parsed| parsed.time_zone);
    }
    let parsed = parse_iso_zoned_base_fields(base)?;
    if parsed.z_designator {
        return Some("UTC".into());
    }
    if !parsed.time_zone_offset_syntax {
        return None;
    }
    canonical_time_zone(&format_offset_nanoseconds(parsed.offset_nanoseconds?))
}

pub(super) fn zoned_local_epoch(local: chrono::NaiveDateTime, zone: &str) -> Option<i128> {
    zoned_local_epoch_with_disambiguation(local, zone, "compatible")
}

pub(crate) fn timezone_start_of_day_epoch(
    date: crate::temporal_date::IsoDate,
    time_zone: &str,
) -> Option<i128> {
    if let Some(offset) = fixed_time_zone_offset_nanoseconds(time_zone) {
        return local_epoch_from_iso_fields(date, [0; ZONED_TIME_FIELD_COUNT]).checked_sub(offset);
    }
    let zone = time_zone.parse::<chrono_tz::Tz>().ok()?;
    let date = chrono::NaiveDate::from_ymd_opt(date.year, date.month, date.day)?;
    for minute in 0..=START_OF_DAY_SEARCH_LIMIT_MINUTES {
        let local = date
            .and_hms_opt(0, 0, 0)?
            .checked_add_signed(Duration::minutes(minute))?;
        let instant = match zone.from_local_datetime(&local) {
            chrono::LocalResult::Single(value) => value,
            chrono::LocalResult::Ambiguous(first, second) => {
                if first.timestamp() <= second.timestamp() {
                    first
                } else {
                    second
                }
            }
            chrono::LocalResult::None => continue,
        };
        return Some(i128::from(instant.timestamp()) * NANOSECONDS_PER_SECOND);
    }
    None
}

pub(crate) fn zoned_local_epoch_with_disambiguation(
    local: chrono::NaiveDateTime,
    zone: &str,
    disambiguation: &str,
) -> Option<i128> {
    let instant = if zone.starts_with(['+', '-']) {
        let offset_seconds = quench_temporal::offset_seconds(zone);
        let utc = local
            .and_utc()
            .checked_sub_signed(Duration::seconds(i64::from(offset_seconds)))?;
        i128::from(utc.timestamp()) * NANOSECONDS_PER_SECOND
            + i128::from(utc.timestamp_subsec_nanos())
    } else {
        let zone = zone.parse::<chrono_tz::Tz>().ok()?;
        let instant =
            quench_runtime::vm::local_time::resolve_local_datetime(local, &zone, disambiguation)?;
        i128::from(instant.timestamp()) * NANOSECONDS_PER_SECOND
            + i128::from(instant.timestamp_subsec_nanos())
    };
    (instant.unsigned_abs() <= MAX_EPOCH_NANOSECONDS as u128).then_some(instant)
}

pub(crate) fn zoned_local_epoch_from_iso_fields(
    date: crate::temporal_date::IsoDate,
    time: [u32; 6],
    zone: &str,
    disambiguation: &str,
) -> Option<i128> {
    if time
        .iter()
        .zip(ZONED_DATE_TIME_TIME_FIELD_LIMITS)
        .any(|(field, limit)| *field > limit as u32)
    {
        return None;
    }
    let local_epoch = local_epoch_from_iso_fields(date, time);
    if let Some(offset) = fixed_time_zone_offset_nanoseconds(zone) {
        return local_epoch.checked_sub(offset);
    }
    let [hour, minute, second, millisecond, microsecond, nanosecond] = time;
    let [
        _,
        _,
        _,
        millisecond_scale,
        microsecond_scale,
        nanosecond_scale,
    ] = crate::temporal_date_arithmetic::TIME_UNIT_NANOSECOND_SCALES;
    let subsecond = millisecond * millisecond_scale as u32
        + microsecond * microsecond_scale as u32
        + nanosecond * nanosecond_scale as u32;
    let local = chrono::NaiveDate::from_ymd_opt(date.year, date.month, date.day)?
        .and_hms_nano_opt(hour, minute, second, subsecond)?;
    zoned_local_epoch_with_disambiguation(local, zone, disambiguation)
}

pub(crate) fn local_epoch_from_iso_fields(
    date: crate::temporal_date::IsoDate,
    time: [u32; 6],
) -> i128 {
    i128::from(crate::temporal_date::days_from_iso_date(date)) * NANOSECONDS_PER_DAY
        + time
            .iter()
            .zip(crate::temporal_date_arithmetic::TIME_UNIT_NANOSECOND_SCALES)
            .map(|(field, scale)| i128::from(*field) * scale)
            .sum::<i128>()
}

pub(crate) fn zoned_date_time_fields(epoch: i128, zone: &str) -> Option<[i32; 9]> {
    if let Some(offset) = fixed_time_zone_offset_nanoseconds(zone) {
        return zoned_fields_from_local_epoch(epoch.checked_add(offset)?);
    }
    let timezone = zone.parse::<chrono_tz::Tz>().ok()?;
    let seconds = epoch.div_euclid(NANOSECONDS_PER_SECOND);
    let nanoseconds = epoch.rem_euclid(NANOSECONDS_PER_SECOND) as u32;
    if let Some(utc) = i64::try_from(seconds)
        .ok()
        .and_then(|seconds| Utc.timestamp_opt(seconds, nanoseconds).single())
    {
        return zoned_fields_from_utc(utc, timezone);
    }
    let local = epoch.checked_add(timezone_offset_nanoseconds(zone, epoch).unwrap_or_default())?;
    zoned_fields_from_local_epoch(local)
}

/// The calendar and clock fields of a local nanosecond count since the epoch.
fn zoned_fields_from_local_epoch(local: i128) -> Option<[i32; 9]> {
    let date_days = i64::try_from(local.div_euclid(NANOSECONDS_PER_DAY)).ok()?;
    let date = quench_temporal::civil_from_days(date_days)?;
    let date =
        crate::temporal_date::checked_iso_date(date.year, date.month as i32, date.day as i32)?;
    zoned_fields_from_date_and_time(date, local.rem_euclid(NANOSECONDS_PER_DAY))
}

/// The calendar and clock fields of a UTC instant in a time zone, with the zone's offset.
fn zoned_fields_from_utc(utc: chrono::DateTime<Utc>, timezone: chrono_tz::Tz) -> Option<[i32; 9]> {
    let offset = timezone
        .offset_from_utc_datetime(&utc.naive_utc())
        .fix()
        .local_minus_utc();
    let local = utc
        .naive_utc()
        .checked_add_signed(Duration::seconds(i64::from(offset)))?;
    let subsecond = local.and_utc().timestamp_subsec_nanos();
    let date = crate::temporal_date::checked_iso_date(
        local.year(),
        i32::try_from(local.month()).ok()?,
        i32::try_from(local.day()).ok()?,
    )?;
    let time = i128::from(local.hour()) * NANOSECONDS_PER_HOUR
        + i128::from(local.minute()) * NANOSECONDS_PER_MINUTE
        + i128::from(local.second()) * NANOSECONDS_PER_SECOND
        + i128::from(subsecond);
    zoned_fields_from_date_and_time(date, time)
}

pub(super) fn zoned_fields_from_date_and_time(
    date: crate::temporal_date::IsoDate,
    mut time: i128,
) -> Option<[i32; 9]> {
    let hour = time / NANOSECONDS_PER_HOUR;
    time %= NANOSECONDS_PER_HOUR;
    let minute = time / NANOSECONDS_PER_MINUTE;
    time %= NANOSECONDS_PER_MINUTE;
    let second = time / NANOSECONDS_PER_SECOND;
    time %= NANOSECONDS_PER_SECOND;
    let millisecond = time / i128::from(NANOSECONDS_PER_MILLISECOND);
    time %= i128::from(NANOSECONDS_PER_MILLISECOND);
    let microsecond = time / i128::from(NANOSECONDS_PER_MICROSECOND);
    let nanosecond = time % i128::from(NANOSECONDS_PER_MICROSECOND);
    Some([
        date.year,
        date.month as i32,
        date.day as i32,
        i32::try_from(hour).ok()?,
        i32::try_from(minute).ok()?,
        i32::try_from(second).ok()?,
        i32::try_from(millisecond).ok()?,
        i32::try_from(microsecond).ok()?,
        i32::try_from(nanosecond).ok()?,
    ])
}

pub(super) fn find_time_zone_transition(
    time_zone: &str,
    epoch: i128,
    direction: &str,
) -> Option<i128> {
    if time_zone.starts_with(['+', '-']) || time_zone.eq_ignore_ascii_case("utc") {
        return None;
    }
    let zone = time_zone.parse::<chrono_tz::Tz>().ok()?;
    let offset_at = |instant: i128| -> Option<i32> {
        let seconds = i64::try_from(instant.div_euclid(NANOSECONDS_PER_SECOND)).ok()?;
        let nanoseconds = u32::try_from(instant.rem_euclid(NANOSECONDS_PER_SECOND)).ok()?;
        zone.timestamp_opt(seconds, nanoseconds)
            .single()
            .map(|date| date.offset().fix().local_minus_utc())
    };
    let base_offset = transition_base_offset(&offset_at, epoch, direction)?;
    let next = direction == "next";
    let mut previous = epoch;
    for _ in 0..TIME_ZONE_TRANSITION_SEARCH_LIMIT {
        let candidate = if next {
            previous.checked_add(NANOSECONDS_PER_DAY)?
        } else {
            previous.checked_sub(NANOSECONDS_PER_DAY)?
        };
        if candidate.unsigned_abs() > MAX_EPOCH_NANOSECONDS as u128 {
            return None;
        }
        if offset_at(candidate)? != base_offset {
            return bisect_offset_change(&offset_at, previous, candidate, base_offset, next);
        }
        previous = candidate;
    }
    None
}

/// The offset that a transition search compares against: the offset at `epoch`, or, searching
/// backwards, the offset just before `epoch` when that differs from it.
fn transition_base_offset(
    offset_at: &impl Fn(i128) -> Option<i32>,
    epoch: i128,
    direction: &str,
) -> Option<i32> {
    let current_offset = offset_at(epoch)?;
    if direction != "previous" {
        return Some(current_offset);
    }
    let previous_offset = offset_at(epoch.checked_sub(NANOSECOND)?)?;
    Some(if previous_offset != current_offset {
        previous_offset
    } else {
        current_offset
    })
}

/// Narrows the bracket `[previous, candidate]` (ordered by search direction) to the first
/// instant whose offset leaves `base_offset` in the search direction.
fn bisect_offset_change(
    offset_at: &impl Fn(i128) -> Option<i32>,
    previous: i128,
    candidate: i128,
    base_offset: i32,
    next: bool,
) -> Option<i128> {
    let (mut low, mut high) = if next {
        (previous, candidate)
    } else {
        (candidate, previous)
    };
    while high - low > NANOSECOND {
        let middle = low + (high - low) / BISECTION_DIVISOR;
        let matches_base = offset_at(middle)? == base_offset;
        if matches_base == next {
            low = middle;
        } else {
            high = middle;
        }
    }
    Some(high)
}

pub(super) fn zoned_date_time_day_bounds(
    epoch_nanoseconds: i128,
    time_zone: &str,
) -> Option<(i128, i128)> {
    let fields = zoned_date_time_fields(epoch_nanoseconds, time_zone)?;
    let date = chrono::NaiveDate::from_ymd_opt(
        fields[ZONED_FIELD_YEAR],
        u32::try_from(fields[ZONED_FIELD_MONTH]).ok()?,
        u32::try_from(fields[ZONED_FIELD_DAY]).ok()?,
    )?;
    let start = timezone_start_of_day_epoch(
        crate::temporal_date::IsoDate {
            year: date.year(),
            month: date.month(),
            day: date.day(),
        },
        time_zone,
    )?;
    let mut next_date = date;
    for _ in 0..SKIPPED_START_OF_DAY_SEARCH_LIMIT_DAYS {
        next_date = next_date.succ_opt()?;
        let iso_date = crate::temporal_date::IsoDate {
            year: next_date.year(),
            month: next_date.month(),
            day: next_date.day(),
        };
        if let Some(next) = timezone_start_of_day_epoch(iso_date, time_zone) {
            return Some((start, next));
        }
    }
    None
}
