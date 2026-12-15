use super::*;

pub(super) fn format_fraction(nanoseconds: i32, digits: usize) -> String {
    if digits == 0 {
        return String::new();
    }
    let scale = DECIMAL_RADIX.pow((MAX_FRACTION_DIGITS - digits) as u32);
    format!(".{:0digits$}", nanoseconds as u32 / scale)
}

pub(super) fn format_zoned_time(
    fields: &[i32; 9],
    fraction: &str,
    smallest_unit: Option<StringUnit>,
) -> String {
    let hour = format!("{:02}", fields[ZONED_FIELD_HOUR]);
    match smallest_unit {
        Some(StringUnit::Minute) => format!("{hour}:{:02}", fields[ZONED_FIELD_MINUTE]),
        None
        | Some(
            StringUnit::Second
            | StringUnit::Millisecond
            | StringUnit::Microsecond
            | StringUnit::Nanosecond,
        ) => format!(
            "{hour}:{:02}:{:02}{fraction}",
            fields[ZONED_FIELD_MINUTE], fields[ZONED_FIELD_SECOND]
        ),
    }
}

pub(super) fn format_calendar_annotation(calendar: CalendarId, calendar_name: &str) -> String {
    match calendar_name {
        "never" => String::new(),
        "auto" if calendar == CalendarId::Iso8601 => String::new(),
        "critical" => format!("[!u-ca={}]", calendar.name()),
        _ => format!("[u-ca={}]", calendar.name()),
    }
}

pub(super) fn format_time_zone_annotation(time_zone: &str, time_zone_name: &str) -> String {
    match time_zone_name {
        "never" => String::new(),
        "critical" => format!("[!{time_zone}]"),
        _ => format!("[{time_zone}]"),
    }
}

pub(super) fn format_iso_year(year: i32) -> String {
    if (0..=MAX_BASIC_ISO_YEAR).contains(&year) {
        format!("{year:0width$}", width = ISO_YEAR_DIGITS)
    } else if year < 0 {
        format!(
            "-{year_abs:0width$}",
            year_abs = year.unsigned_abs(),
            width = EXTENDED_YEAR_DIGITS
        )
    } else {
        format!("+{year:0width$}", width = EXTENDED_YEAR_DIGITS)
    }
}

pub(crate) fn format_offset_nanoseconds(offset: i128) -> String {
    let sign = if offset < 0 { '-' } else { '+' };
    let seconds = offset.unsigned_abs() / NANOSECONDS_PER_SECOND as u128;
    let hours = seconds / SECONDS_PER_HOUR as u128;
    let minutes = seconds / SECONDS_PER_MINUTE as u128 % SECONDS_PER_MINUTE as u128;
    let seconds = seconds % SECONDS_PER_MINUTE as u128;
    if seconds == 0 {
        format!("{sign}{hours:02}:{minutes:02}")
    } else {
        format!("{sign}{hours:02}:{minutes:02}:{seconds:02}")
    }
}
