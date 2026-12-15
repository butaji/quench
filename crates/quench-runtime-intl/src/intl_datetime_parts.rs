use chrono::{Datelike, Timelike};
use quench_intl::CalendarId;

mod names;
mod reorder;

use names::{cyclic_year_name, day_period_value, era_code_value, format_weekday, month_value};
use reorder::reorder_numeric_date_parts;

const FIRST_MONTH_NUMBER: u32 = 1;
const MONTHS_PER_YEAR: usize = 12;
const HOURS_PER_DAY: u32 = 24;
const HOURS_PER_HALF_DAY: u32 = 12;
const YEARS_PER_CENTURY: i32 = 100;
use quench_runtime::units::DECIMAL_RADIX;
const FULL_FRACTION_DIGITS: u32 = 3;
const TWO_DIGIT_WIDTH: usize = 2;
const FIRST_WEEKDAY_CHAR: usize = 1;
const SHORT_WEEKDAY_LENGTH: usize = 3;
const SHORT_MONTH_LENGTH: usize = 3;
const DAYS_PER_WEEK: usize = 7;
const DAYS_PER_WEEK_U32: u32 = DAYS_PER_WEEK as u32;
const EVENING_START_HOUR: u32 = 18;
const NIGHT_END_HOUR: u32 = 5;
const MORNING_START_HOUR: u32 = 6;
const MORNING_END_HOUR: u32 = 11;
const NOON_HOUR: u32 = 12;
const EVENING_END_HOUR: u32 = 21;
const LATE_NIGHT_START_HOUR: u32 = EVENING_END_HOUR + 1;
const PERIOD_NOON: &str = "noon";
const PERIOD_NARROW_NOON: &str = "n";
const CYCLIC_STEM_COUNT: usize = 10;
const CYCLIC_BRANCH_COUNT: usize = 12;
const LEAP_MONTH_SUFFIX: &str = "bis";
const MONTH_CODE_PREFIX: char = 'M';
const LEAP_MONTH_CODE_SUFFIX: char = 'L';
const FORMAT_STYLE_FULL: &str = "full";
const FORMAT_STYLE_LONG: &str = "long";
const FORMAT_STYLE_MEDIUM: &str = "medium";
const FORMAT_STYLE_SHORT: &str = "short";

#[derive(Clone)]
pub(super) struct DateTimeFields {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub month_code: Option<String>,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
    pub millisecond: u32,
    pub weekday: u32,
    pub has_date: bool,
    pub has_time: bool,
    pub is_temporal: bool,
    pub temporal_kind: Option<TemporalKind>,
    pub calendar: Option<CalendarId>,
    pub related_year: Option<i32>,
    pub cyclic_year: Option<u8>,
    pub era: Option<String>,
    pub era_year: Option<i32>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum TemporalKind {
    PlainDate,
    PlainDateTime,
    PlainMonthDay,
    PlainYearMonth,
    PlainTime,
    Instant,
    ZonedDateTime,
}

impl DateTimeFields {
    pub(super) fn from_date(date: &chrono::DateTime<chrono::FixedOffset>) -> Self {
        Self::from_components(
            date.year(),
            date.month(),
            date.day(),
            date.hour(),
            date.minute(),
            date.second(),
            date.timestamp_subsec_millis(),
        )
    }

    pub(super) fn from_components(
        year: i32,
        month: u32,
        day: u32,
        hour: u32,
        minute: u32,
        second: u32,
        millisecond: u32,
    ) -> Self {
        Self {
            year,
            month,
            day,
            month_code: None,
            hour,
            minute,
            second,
            millisecond,
            weekday: crate::temporal_date::iso_day_of_week(crate::temporal_date::IsoDate {
                year,
                month,
                day,
            }),
            has_date: true,
            has_time: true,
            is_temporal: false,
            temporal_kind: None,
            calendar: None,
            related_year: None,
            cyclic_year: None,
            era: None,
            era_year: None,
        }
    }
}

#[derive(Default)]
pub(super) struct DateTimePartOptions {
    pub locale: Option<String>,
    pub weekday: Option<String>,
    pub era: Option<String>,
    pub year: Option<String>,
    pub month: Option<String>,
    pub day: Option<String>,
    pub hour: Option<String>,
    pub minute: Option<String>,
    pub second: Option<String>,
    pub day_period: Option<String>,
    pub hour_cycle: Option<String>,
    pub fractional_second_digits: Option<u32>,
    pub time_zone_name: Option<String>,
}

pub(super) fn apply_date_style(options: &mut DateTimePartOptions, style: &str) {
    if style == FORMAT_STYLE_FULL {
        options.weekday = Some("long".into());
    }
    match style {
        FORMAT_STYLE_FULL | FORMAT_STYLE_LONG => {
            options.month = Some("long".into());
            options.day = Some("numeric".into());
            options.year = Some("numeric".into());
        }
        FORMAT_STYLE_MEDIUM => {
            options.month = Some("short".into());
            options.day = Some("numeric".into());
            options.year = Some("numeric".into());
        }
        FORMAT_STYLE_SHORT => {
            options.month = Some("numeric".into());
            options.day = Some("numeric".into());
            options.year = Some("2-digit".into());
        }
        _ => {}
    }
}

pub(super) fn apply_time_style(options: &mut DateTimePartOptions, style: &str) {
    options.hour.get_or_insert_with(|| "numeric".into());
    options.minute.get_or_insert_with(|| "2-digit".into());
    if style != FORMAT_STYLE_SHORT {
        options.second.get_or_insert_with(|| "2-digit".into());
    }
}

pub(super) fn format_parts(
    fields: &DateTimeFields,
    options: &DateTimePartOptions,
) -> Vec<(String, String)> {
    let has_date = has_date_parts(fields, options);
    let has_time = has_time_parts(fields, options);
    let mut parts = Vec::new();
    if has_date {
        append_date(&mut parts, fields, options);
    }
    if has_date && has_time {
        push(&mut parts, "literal", ", ");
    }
    if has_time {
        append_time(&mut parts, fields, options);
    }
    if !fields.is_temporal
        && let Some(name) = &options.time_zone_name
    {
        if !parts.is_empty() {
            push(&mut parts, "literal", " ");
        }
        push(&mut parts, "timeZoneName", name.clone());
    }
    parts
}

fn has_date_parts(fields: &DateTimeFields, options: &DateTimePartOptions) -> bool {
    fields.has_date
        && (options.year.is_some()
            || options.month.is_some()
            || options.day.is_some()
            || options.weekday.is_some()
            || options.era.is_some())
}

fn has_time_parts(fields: &DateTimeFields, options: &DateTimePartOptions) -> bool {
    fields.has_time
        && (options.hour.is_some()
            || options.minute.is_some()
            || options.second.is_some()
            || options.day_period.is_some())
}

fn append_date(
    parts: &mut Vec<(String, String)>,
    fields: &DateTimeFields,
    options: &DateTimePartOptions,
) {
    let date_parts_start = parts.len();
    append_weekday_part(parts, fields, options);
    append_month_part(parts, fields, options);
    append_day_part(parts, fields, options);
    append_year_part(parts, fields, options);
    if let (Some(style), Some(code)) = (&options.era, fields.era.as_deref()) {
        push(parts, "literal", " ");
        push(parts, "era", era_code_value(code, style));
    }
    reorder_numeric_date_parts(parts, date_parts_start, fields, options);
}

fn append_weekday_part(
    parts: &mut Vec<(String, String)>,
    fields: &DateTimeFields,
    options: &DateTimePartOptions,
) {
    if let Some(style) = &options.weekday {
        push(parts, "weekday", format_weekday(fields, style));
        if options.month.is_some() || options.day.is_some() || options.year.is_some() {
            push(parts, "literal", ", ");
        }
    }
}

fn textual_month(options: &DateTimePartOptions) -> bool {
    options
        .month
        .as_deref()
        .is_some_and(|style| matches!(style, "long" | "short" | "narrow"))
}

fn append_month_part(
    parts: &mut Vec<(String, String)>,
    fields: &DateTimeFields,
    options: &DateTimePartOptions,
) {
    let Some(style) = options.month.as_deref() else {
        return;
    };
    let value = month_value(fields, style, options.locale.as_deref());
    let value = if fields
        .month_code
        .as_deref()
        .is_some_and(|code| code.ends_with(LEAP_MONTH_CODE_SUFFIX))
        && fields.calendar != Some(CalendarId::Hebrew)
        && matches!(style, "numeric" | "2-digit")
    {
        format!("{value}{LEAP_MONTH_SUFFIX}")
    } else {
        value
    };
    push(parts, "month", value);
}

fn append_day_part(
    parts: &mut Vec<(String, String)>,
    fields: &DateTimeFields,
    options: &DateTimePartOptions,
) {
    let Some(style) = &options.day else {
        return;
    };
    if options.month.is_some() {
        push(
            parts,
            "literal",
            if textual_month(options) { " " } else { "/" },
        );
    }
    let value = if style == "2-digit" {
        format!("{:0width$}", fields.day, width = TWO_DIGIT_WIDTH)
    } else {
        fields.day.to_string()
    };
    push(parts, "day", value);
}

fn append_year_part(
    parts: &mut Vec<(String, String)>,
    fields: &DateTimeFields,
    options: &DateTimePartOptions,
) {
    let Some(style) = &options.year else {
        return;
    };
    if options.month.is_some() {
        push(
            parts,
            "literal",
            if textual_month(options) { ", " } else { "/" },
        );
    } else if options.day.is_some() {
        push(parts, "literal", " ");
    }
    if let Some(related_year) = fields.related_year {
        push_related_year(parts, fields, options, related_year);
        return;
    }
    let display_year = fields.era_year.unwrap_or(fields.year);
    let value = if style == "2-digit" {
        format!(
            "{:0width$}",
            display_year.rem_euclid(YEARS_PER_CENTURY),
            width = TWO_DIGIT_WIDTH
        )
    } else {
        display_year.to_string()
    };
    push(parts, "year", value);
}

fn push_related_year(
    parts: &mut Vec<(String, String)>,
    fields: &DateTimeFields,
    options: &DateTimePartOptions,
    related_year: i32,
) {
    push(parts, "relatedYear", related_year.to_string());
    if let Some(cyclic_year) = fields.cyclic_year
        && options
            .month
            .as_deref()
            .is_none_or(|style| !matches!(style, "long" | "short" | "narrow"))
    {
        push(
            parts,
            "yearName",
            cyclic_year_name(cyclic_year, options.locale.as_deref()),
        );
        if options
            .locale
            .as_deref()
            .is_some_and(|locale| locale.starts_with("zh"))
        {
            push(parts, "literal", "年");
        }
    }
}

fn append_time(
    parts: &mut Vec<(String, String)>,
    fields: &DateTimeFields,
    options: &DateTimePartOptions,
) {
    if options.hour.is_none() && options.minute.is_none() && options.second.is_none() {
        if let Some(style) = &options.day_period {
            push(parts, "dayPeriod", day_period_value(fields.hour, style));
        }
        return;
    }
    let hour_cycle = options.hour_cycle.as_deref().unwrap_or("h12");
    let hour12 = matches!(hour_cycle, "h11" | "h12");
    append_hour_part(
        parts,
        options,
        clock_hour(fields.hour, hour_cycle),
        hour_cycle,
    );
    append_minute_and_second(parts, fields, options);
    if options.hour.is_some() && (hour12 || options.day_period.is_some()) {
        append_day_period_suffix(parts, fields, options);
    }
}

fn clock_hour(hour: u32, hour_cycle: &str) -> u32 {
    match hour_cycle {
        "h11" => hour % HOURS_PER_HALF_DAY,
        "h12" => match hour % HOURS_PER_HALF_DAY {
            0 => HOURS_PER_HALF_DAY,
            hour => hour,
        },
        "h24" => match hour {
            0 => HOURS_PER_DAY,
            hour => hour,
        },
        _ => hour,
    }
}

fn append_hour_part(
    parts: &mut Vec<(String, String)>,
    options: &DateTimePartOptions,
    hour: u32,
    hour_cycle: &str,
) {
    let Some(style) = &options.hour else {
        return;
    };
    let value = if style == "2-digit" || matches!(hour_cycle, "h23" | "h24") {
        format!("{hour:0width$}", width = TWO_DIGIT_WIDTH)
    } else {
        hour.to_string()
    };
    push(parts, "hour", value);
}

fn append_minute_and_second(
    parts: &mut Vec<(String, String)>,
    fields: &DateTimeFields,
    options: &DateTimePartOptions,
) {
    if options.minute.is_some() {
        if options.hour.is_some() {
            push(parts, "literal", ":");
        }
        let value = format!("{:0width$}", fields.minute, width = TWO_DIGIT_WIDTH);
        push(parts, "minute", value);
    }
    if options.second.is_none() {
        return;
    }
    if options.hour.is_some() || options.minute.is_some() {
        push(parts, "literal", ":");
    }
    let value = format!("{:0width$}", fields.second, width = TWO_DIGIT_WIDTH);
    push(parts, "second", value);
    if let Some(digits) = options.fractional_second_digits
        && (1..=FULL_FRACTION_DIGITS).contains(&digits)
    {
        let divisor = DECIMAL_RADIX.pow(FULL_FRACTION_DIGITS - digits);
        push(parts, "literal", ".");
        push(
            parts,
            "fractionalSecond",
            format!(
                "{:0width$}",
                fields.millisecond / divisor,
                width = digits as usize
            ),
        );
    }
}

fn append_day_period_suffix(
    parts: &mut Vec<(String, String)>,
    fields: &DateTimeFields,
    options: &DateTimePartOptions,
) {
    push(parts, "literal", " ");
    let value = options.day_period.as_deref().map_or_else(
        || {
            if fields.hour < HOURS_PER_HALF_DAY {
                "AM"
            } else {
                "PM"
            }
        },
        |style| day_period_value(fields.hour, style),
    );
    push(parts, "dayPeriod", value);
}

fn push(parts: &mut Vec<(String, String)>, kind: &str, value: impl Into<String>) {
    parts.push((kind.to_string(), value.into()));
}
