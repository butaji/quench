use super::*;

/// The colon count of an extended offset with seconds (`+hh:mm:ss`), and the digit counts of a
/// basic offset with minutes (`+hhmm`) and with seconds (`+hhmmss`).
const EXTENDED_OFFSET_SECONDS_COLONS: usize = 2;
const BASIC_OFFSET_MINUTES_LENGTH: usize = 4;
const BASIC_OFFSET_SECONDS_LENGTH: usize = 6;
/// The UTC offset text that a `Z` designator stands for.
const UTC_OFFSET_TEXT: &str = "+00:00";

pub(super) fn parse_zoned_date_time_string(text: &str) -> Option<ParsedZonedDateTimeString> {
    let (base, annotation_text) = text.split_once('[')?;
    let mut rest = annotation_text;
    let mut time_zone = None;
    let mut calendar = None;
    loop {
        let (annotation, tail) = rest.split_once(']')?;
        let body = annotation.strip_prefix('!').unwrap_or(annotation);
        if let Some((key, value)) = body.split_once('=') {
            if key == "u-ca" {
                calendar.get_or_insert(value);
            } else if annotation.starts_with('!') {
                return None;
            }
        } else if time_zone.replace(body).is_some() {
            return None;
        }
        if tail.is_empty() {
            break;
        }
        rest = tail.strip_prefix('[')?;
    }
    let time_zone = canonical_time_zone(time_zone?)?;
    let calendar = match calendar {
        Some(name) => crate::temporal_date_parse::parse_calendar_identifier(name)?,
        None => CalendarId::Iso8601,
    };
    let local = parse_iso_zoned_base_fields(base)?;
    Some(ParsedZonedDateTimeString {
        time_zone,
        calendar,
        local,
    })
}

pub(crate) fn parse_relative_date_details(
    text: &str,
) -> Option<(crate::temporal_date::IsoDate, Option<ZonedDateTimeRecord>)> {
    let (local, zoned_epoch_nanoseconds) = if let Some(parsed) = parse_zoned_date_time_string(text)
    {
        let local = parsed.local;
        let record = resolve_zoned_date_time_string(parsed, "reject", "compatible")?;
        (local, Some(record))
    } else {
        let (base, annotations) = text
            .split_once('[')
            .map_or((text, None), |(base, tail)| (base, Some(tail)));
        if let Some(annotations) = annotations {
            let (calendar, tail) = annotations.split_once(']')?;
            let calendar = calendar.strip_prefix('!').unwrap_or(calendar);
            if !calendar.starts_with("u-ca=") || !tail.is_empty() {
                return None;
            }
            crate::temporal_date_parse::parse_calendar_identifier_name(
                calendar.strip_prefix("u-ca=")?,
            )?;
        }
        (parse_iso_zoned_base_fields(base)?, None)
    };
    if local.z_designator && !text.contains('[') {
        return None;
    }
    let date = local.date;
    crate::temporal_date::checked_iso_date(date.year, date.month as i32, date.day as i32)?;
    let mut time = [0; ZONED_TIME_FIELD_COUNT];
    for (target, field) in time.iter_mut().zip(local.time) {
        *target = i32::try_from(field).ok()?;
    }
    crate::temporal_plain_date_time_conversion::is_within_bounds(
        (date.year, date.month, date.day),
        time,
    )
    .then_some((date, zoned_epoch_nanoseconds))
}

pub(super) fn resolve_zoned_date_time_string(
    parsed: ParsedZonedDateTimeString,
    offset_mode: &str,
    disambiguation: &str,
) -> Option<ZonedDateTimeRecord> {
    let ParsedZonedDateTimeString {
        time_zone,
        calendar,
        local,
    } = parsed;
    let local_epoch_nanoseconds = local_epoch_from_iso_fields(local.date, local.time);
    if local_epoch_nanoseconds < -MAX_EPOCH_NANOSECONDS && !matches!(offset_mode, "use" | "ignore")
    {
        return None;
    }
    let epoch_nanoseconds = if local.date_only && local.offset_nanoseconds.is_none() {
        timezone_start_of_day_epoch(local.date, &time_zone)?
    } else {
        resolve_zoned_local_epoch(
            local.date,
            local.time,
            &time_zone,
            local_epoch_nanoseconds,
            local.offset_nanoseconds,
            local.z_designator,
            local.offset_minute_precision,
            offset_mode,
            disambiguation,
        )?
    };
    if epoch_nanoseconds.unsigned_abs() > MAX_EPOCH_NANOSECONDS as u128 {
        return None;
    }
    Some(ZonedDateTimeRecord {
        epoch_nanoseconds,
        time_zone,
        calendar,
    })
}

pub(super) fn resolve_zoned_local_epoch(
    date: crate::temporal_date::IsoDate,
    time: [u32; 6],
    time_zone: &str,
    local_epoch: i128,
    offset: Option<i128>,
    z_designator: bool,
    offset_minute_precision: bool,
    offset_mode: &str,
    disambiguation: &str,
) -> Option<i128> {
    let zone_epoch = || zoned_local_epoch_from_iso_fields(date, time, time_zone, disambiguation);
    let Some(offset) = offset else {
        return zone_epoch();
    };
    let offset_epoch = local_epoch.checked_sub(offset)?;
    if offset_mode == "use" || z_designator {
        return Some(offset_epoch);
    }
    if offset_mode == "ignore" {
        return zone_epoch();
    }
    match offset_matches_zone(
        local_epoch,
        offset_epoch,
        offset,
        time_zone,
        offset_minute_precision,
    ) {
        OffsetMatch::Resolved(epoch) => epoch,
        OffsetMatch::Unmatched => (offset_mode == "prefer").then(zone_epoch).flatten(),
    }
}

/// How a written offset compares with the time zone's offset at the candidate epoch.
enum OffsetMatch {
    /// The offset agrees with the zone, or a minute-precision offset resolves the local time.
    Resolved(Option<i128>),
    /// Neither agrees, so the offset mode decides.
    Unmatched,
}

fn offset_matches_zone(
    local_epoch: i128,
    offset_epoch: i128,
    offset: i128,
    time_zone: &str,
    offset_minute_precision: bool,
) -> OffsetMatch {
    if offset_minute_precision
        && let Some(epoch) =
            minute_precision_offset_epoch(local_epoch, offset_epoch, offset, time_zone)
    {
        return OffsetMatch::Resolved(Some(epoch));
    }
    let actual_offset = fixed_time_zone_offset_nanoseconds(time_zone)
        .or_else(|| timezone_offset_nanoseconds(time_zone, offset_epoch));
    if actual_offset == Some(offset) {
        return OffsetMatch::Resolved(Some(offset_epoch));
    }
    if offset_minute_precision
        && let Some(actual_offset) = actual_offset
        && actual_offset.abs_diff(offset) <= OFFSET_MATCH_TOLERANCE_NANOSECONDS as u128
    {
        return OffsetMatch::Resolved(local_epoch.checked_sub(actual_offset));
    }
    OffsetMatch::Unmatched
}

pub(crate) fn relative_offset_epoch(
    date: crate::temporal_date::IsoDate,
    time: [i32; 6],
    time_zone: &str,
    offset: &str,
) -> Option<i128> {
    let offset = parse_offset_nanoseconds(offset)?;
    let time = time.map(|field| field as u32);
    let local_epoch = local_epoch_from_iso_fields(date, time);
    resolve_zoned_local_epoch(
        date,
        time,
        time_zone,
        local_epoch,
        Some(offset),
        false,
        false,
        "reject",
        "compatible",
    )
}

pub(super) fn minute_precision_offset_epoch(
    local_epoch: i128,
    offset_epoch: i128,
    offset: i128,
    time_zone: &str,
) -> Option<i128> {
    let probes = [
        offset_epoch.checked_sub(OFFSET_MATCH_TOLERANCE_NANOSECONDS)?,
        offset_epoch,
        offset_epoch.checked_add(OFFSET_MATCH_TOLERANCE_NANOSECONDS)?,
    ];
    let mut earliest = None;
    for probe in probes {
        let Some(candidate_offset) = timezone_offset_nanoseconds(time_zone, probe) else {
            continue;
        };
        if candidate_offset.abs_diff(offset) > OFFSET_MATCH_TOLERANCE_NANOSECONDS as u128 {
            continue;
        }
        let Some(candidate_epoch) = local_epoch.checked_sub(candidate_offset) else {
            continue;
        };
        if timezone_offset_nanoseconds(time_zone, candidate_epoch) != Some(candidate_offset) {
            continue;
        }
        if earliest.is_none_or(|current| candidate_epoch < current) {
            earliest = Some(candidate_epoch);
        }
    }
    earliest
}

pub(crate) fn parse_iso_zoned_base(
    value: &str,
) -> Option<(chrono::NaiveDateTime, Option<i128>, bool)> {
    let parsed = parse_iso_zoned_base_fields(value)?;
    let date =
        chrono::NaiveDate::from_ymd_opt(parsed.date.year, parsed.date.month, parsed.date.day)?;
    let [hour, minute, second, millisecond, microsecond, nanosecond] = parsed.time;
    let subsecond = millisecond * NANOSECONDS_PER_MILLISECOND
        + microsecond * NANOSECONDS_PER_MICROSECOND
        + nanosecond;
    let local = date.and_hms_nano_opt(hour, minute, second, subsecond)?;
    Some((local, parsed.offset_nanoseconds, parsed.leap_second))
}

pub(crate) fn parse_iso_instant_epoch_nanoseconds(value: &str) -> Option<i128> {
    let base = value.split_once('[').map_or(value, |(base, _)| base);
    let parsed = parse_iso_zoned_base_fields(base)?;
    let offset = parsed.offset_nanoseconds?;
    local_epoch_from_iso_fields(parsed.date, parsed.time).checked_sub(offset)
}

pub(super) fn parse_iso_zoned_base_fields(value: &str) -> Option<IsoZonedDateTimeBase> {
    let Some((date, time)) = value.split_once(['T', 't', ' ']) else {
        return date_only_base_fields(value);
    };
    if date == "-000000" || date.starts_with("-000000-") {
        return None;
    }
    let date = parse_iso_zoned_date_fields(date)?;
    let (time, offset_text, z_designator) = split_time_and_offset(time)?;
    let (clock, fraction) = split_clock_and_fraction(time)?;
    let [hour, minute, second] = parse_clock_fields(clock, fraction)?;
    if hour > ISO_HOUR_LIMIT || minute > ISO_MINUTE_LIMIT || second > ISO_LEAP_SECOND {
        return None;
    }
    let leap_second = second == ISO_LEAP_SECOND;
    let second = second.min(ISO_SECOND_LIMIT);
    let nanosecond = fraction.map_or(Some(0), parse_fraction_nanoseconds)?;
    let millisecond = nanosecond / NANOSECONDS_PER_MILLISECOND;
    let microsecond = nanosecond / NANOSECONDS_PER_MICROSECOND % MICROSECONDS_PER_MILLISECOND;
    let nanosecond = nanosecond % NANOSECONDS_PER_MICROSECOND;
    let time_zone_offset_syntax = offset_text.is_none_or(quench_temporal::valid_timezone_offset);
    let offset_minute_precision =
        offset_text.is_some_and(|value| offset_has_minutes(value) && !offset_has_seconds(value));
    let offset = match offset_text {
        Some(value) => Some(parse_offset_nanoseconds(value)?),
        None => None,
    };
    Some(IsoZonedDateTimeBase {
        date,
        time: [hour, minute, second, millisecond, microsecond, nanosecond],
        date_only: false,
        offset_nanoseconds: offset,
        offset_minute_precision,
        time_zone_offset_syntax,
        z_designator,
        leap_second,
    })
}

/// A date-only ISO string: a ZonedDateTime without a time, which is not a `Z` designator.
fn date_only_base_fields(value: &str) -> Option<IsoZonedDateTimeBase> {
    if value.ends_with(['Z', 'z']) {
        return None;
    }
    Some(IsoZonedDateTimeBase {
        date: parse_iso_zoned_date_fields(value)?,
        time: [0; ZONED_TIME_FIELD_COUNT],
        date_only: true,
        offset_nanoseconds: None,
        offset_minute_precision: false,
        time_zone_offset_syntax: true,
        z_designator: false,
        leap_second: false,
    })
}

/// Splits the time part from its trailing offset, returning the offset text and whether the
/// time was marked with a `Z` designator.
fn split_time_and_offset(time: &str) -> Option<(&str, Option<&str>, bool)> {
    if let Some(time) = time.strip_suffix(['Z', 'z']) {
        Some((time, Some(UTC_OFFSET_TEXT), true))
    } else if let Some(index) = time.get(1..)?.find(['+', '-']).map(|index| index + 1) {
        Some((&time[..index], Some(&time[index..]), false))
    } else {
        Some((time, None, false))
    }
}

/// Splits a clock from its fraction, rejecting an empty, over-long, or non-digit fraction.
fn split_clock_and_fraction(time: &str) -> Option<(&str, Option<&str>)> {
    let (clock, fraction) = time
        .split_once(['.', ','])
        .map_or((time, None), |(clock, fraction)| (clock, Some(fraction)));
    if fraction.is_some_and(|fraction| {
        fraction.is_empty()
            || fraction.len() > MAX_FRACTION_DIGITS
            || !fraction.bytes().all(|byte| byte.is_ascii_digit())
    }) {
        return None;
    }
    Some((clock, fraction))
}

/// The hour, minute, and second of a clock in either the extended `hh:mm[:ss]` or the basic
/// `hh[mm[ss]]` form.
fn parse_clock_fields(clock: &str, fraction: Option<&str>) -> Option<[u32; 3]> {
    if clock.contains(':') {
        parse_extended_clock_fields(clock, fraction)
    } else {
        parse_basic_clock_fields(clock, fraction)
    }
}

fn parse_extended_clock_fields(clock: &str, fraction: Option<&str>) -> Option<[u32; 3]> {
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

fn parse_basic_clock_fields(clock: &str, fraction: Option<&str>) -> Option<[u32; 3]> {
    let hour_end = ISO_TIME_FIELD_DIGITS;
    let minute_end = hour_end + ISO_TIME_FIELD_DIGITS;
    let second_end = minute_end + ISO_TIME_FIELD_DIGITS;
    let valid_length =
        clock.len() == hour_end || clock.len() == minute_end || clock.len() == second_end;
    if !clock.bytes().all(|byte| byte.is_ascii_digit())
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

pub(super) fn parse_iso_zoned_date_fields(value: &str) -> Option<crate::temporal_date::IsoDate> {
    let (year_text, month_text, day_text) = if value.starts_with(['+', '-']) {
        let sign = &value[..1];
        let body = value.get(1..)?;
        let year = body.get(..EXTENDED_YEAR_DIGITS)?;
        let remainder = body.get(EXTENDED_YEAR_DIGITS..)?;
        let (month, day) = parse_month_day(remainder)?;
        let year = format!("{sign}{year}");
        return crate::temporal_date::checked_iso_date(
            year.parse().ok()?,
            month.parse().ok()?,
            day.parse().ok()?,
        );
    } else if value.contains('-') {
        let (year, remainder) = value.split_once('-')?;
        if year.len() != ISO_YEAR_DIGITS || !year.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        let (month, day) = parse_extended_month_day(remainder)?;
        (year, month, day)
    } else {
        if value.len() != ISO_YEAR_DIGITS + ISO_MONTH_DIGITS + ISO_DAY_DIGITS {
            return None;
        }
        (
            value.get(..ISO_YEAR_DIGITS)?,
            value.get(ISO_YEAR_DIGITS..ISO_YEAR_DIGITS + ISO_MONTH_DIGITS)?,
            value.get(ISO_YEAR_DIGITS + ISO_MONTH_DIGITS..)?,
        )
    };
    crate::temporal_date::checked_iso_date(
        year_text.parse().ok()?,
        month_text.parse().ok()?,
        day_text.parse().ok()?,
    )
}

pub(super) fn parse_month_day(value: &str) -> Option<(&str, &str)> {
    if value.contains('-') {
        parse_extended_month_day(value)
    } else {
        (value.len() == ISO_MONTH_DIGITS + ISO_DAY_DIGITS).then_some((
            value.get(..ISO_MONTH_DIGITS)?,
            value.get(ISO_MONTH_DIGITS..)?,
        ))
    }
}

pub(super) fn parse_extended_month_day(value: &str) -> Option<(&str, &str)> {
    let value = value.strip_prefix('-').unwrap_or(value);
    let (month, day) = value.split_once('-')?;
    (month.len() == ISO_MONTH_DIGITS && day.len() == ISO_DAY_DIGITS).then_some((month, day))
}

pub(super) fn parse_two_digits(value: &str) -> Option<u32> {
    (value.len() == ISO_TIME_FIELD_DIGITS && value.bytes().all(|byte| byte.is_ascii_digit()))
        .then(|| value.parse().ok())?
}

pub(super) fn parse_fraction_nanoseconds(value: &str) -> Option<u32> {
    let mut digits = value.to_owned();
    digits.extend(std::iter::repeat_n('0', MAX_FRACTION_DIGITS - value.len()));
    digits.parse().ok()
}

pub(super) fn parse_offset_nanoseconds(value: &str) -> Option<i128> {
    if !quench_temporal::valid_date_time_offset(value) {
        return None;
    }
    let sign = if value.starts_with('-') { -1 } else { 1 };
    let (clock, fraction) = value
        .split_once(['.', ','])
        .map_or((value, None), |(clock, fraction)| (clock, Some(fraction)));
    let fraction = fraction
        .map(parse_fraction_nanoseconds)
        .unwrap_or(Some(0))?;
    Some(
        i128::from(quench_temporal::offset_seconds(clock)) * NANOSECONDS_PER_SECOND
            + i128::from(sign) * i128::from(fraction),
    )
}

pub(super) fn offset_has_seconds(value: &str) -> bool {
    let clock = value
        .split_once(['.', ','])
        .map_or(value, |(clock, _)| clock);
    let unsigned = clock.strip_prefix(['+', '-']).unwrap_or(clock);
    unsigned.matches(':').count() == EXTENDED_OFFSET_SECONDS_COLONS
        || unsigned.len() == BASIC_OFFSET_SECONDS_LENGTH
}

pub(super) fn offset_has_minutes(value: &str) -> bool {
    let clock = value
        .split_once(['.', ','])
        .map_or(value, |(clock, _)| clock);
    let unsigned = clock.strip_prefix(['+', '-']).unwrap_or(clock);
    unsigned.contains(':') || unsigned.len() >= BASIC_OFFSET_MINUTES_LENGTH
}
