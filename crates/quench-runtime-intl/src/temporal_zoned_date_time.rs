use crate::intl_prelude::*;
const ZERO_OFFSET_TIME_ZONES: [&str; 5] = ["UTC", "+00", "-00", "+00:00", "-00:00"];
use chrono::{Datelike, Duration, Offset, TimeZone, Timelike, Utc};

pub(super) const MAX_EPOCH_NANOSECONDS: i128 = 8_640_000_000_000_000_000_000;
use quench_runtime::units::NANOSECONDS_PER_SECOND;
const OFFSET_MATCH_TOLERANCE_NANOSECONDS: i128 = 30 * NANOSECONDS_PER_SECOND;
const START_OF_DAY_SEARCH_LIMIT_MINUTES: i64 = 180;
const SKIPPED_START_OF_DAY_SEARCH_LIMIT_DAYS: usize = 4;
const NANOSECOND: i128 = 1;
const MIN_ROUNDING_INCREMENT: i128 = NANOSECOND;
const MAX_SUBSECOND_ROUNDING_INCREMENT: i128 = 1_000;
const NANOSECONDS_PER_MILLISECOND: u32 = 1_000_000;
const NANOSECONDS_PER_MICROSECOND: u32 = 1_000;
const MICROSECONDS_PER_MILLISECOND: u32 = 1_000;
const SECONDS_PER_HOUR: i32 = 3_600;
use crate::temporal_date_parse::EXTENDED_YEAR_DIGITS;
use crate::temporal_date_parse::ISO_YEAR_DIGITS;
use quench_runtime::units::SECONDS_PER_MINUTE;
const ZONED_DATE_TIME_TIME_FIELD_LIMITS: [i32; 6] = [23, 59, 59, 999, 999, 999];
use crate::temporal_date::MAX_BASIC_ISO_YEAR;
use crate::temporal_date_parse::ISO_DAY_DIGITS;
use crate::temporal_date_parse::ISO_MONTH_DIGITS;
use crate::temporal_date_parse::MAX_FRACTION_DIGITS;
const ISO_TIME_FIELD_DIGITS: usize = 2;
const ISO_HOUR_LIMIT: u32 = 23;
const ISO_MINUTE_LIMIT: u32 = 59;
const ISO_SECOND_LIMIT: u32 = 59;
const ISO_LEAP_SECOND: u32 = ISO_SECOND_LIMIT + 1;
const NANOSECONDS_PER_MINUTE: i128 = SECONDS_PER_MINUTE as i128 * NANOSECONDS_PER_SECOND;
const NANOSECONDS_PER_HOUR: i128 = SECONDS_PER_HOUR as i128 * NANOSECONDS_PER_SECOND;
const HOURS_PER_DAY: i128 = 24;
const TIME_ZONE_TRANSITION_SEARCH_LIMIT: usize = 200_000;
const ZONED_DATE_TIME_ROUND_UNITS: [(&str, i128, i128); 7] = [
    ("day", NANOSECONDS_PER_DAY, MIN_ROUNDING_INCREMENT),
    ("hour", NANOSECONDS_PER_HOUR, HOURS_PER_DAY),
    ("minute", NANOSECONDS_PER_MINUTE, SECONDS_PER_MINUTE as i128),
    ("second", NANOSECONDS_PER_SECOND, SECONDS_PER_MINUTE as i128),
    (
        "millisecond",
        NANOSECONDS_PER_MILLISECOND as i128,
        MAX_SUBSECOND_ROUNDING_INCREMENT,
    ),
    (
        "microsecond",
        NANOSECONDS_PER_MICROSECOND as i128,
        MAX_SUBSECOND_ROUNDING_INCREMENT,
    ),
    ("nanosecond", NANOSECOND, MAX_SUBSECOND_ROUNDING_INCREMENT),
];
const ZONED_DATE_TIME_DIFFERENCE_UNITS: [&str; 10] = [
    "year",
    "month",
    "week",
    "day",
    "hour",
    "minute",
    "second",
    "millisecond",
    "microsecond",
    "nanosecond",
];
pub(super) const NANOSECONDS_PER_DAY: i128 = HOURS_PER_DAY * NANOSECONDS_PER_HOUR;
const FRACTIONAL_MILLISECOND_DIGITS: usize = 3;
const FRACTIONAL_MICROSECOND_DIGITS: usize = 6;
const SMALLEST_UNITS: [&str; 5] = [
    "minute",
    "second",
    "millisecond",
    "microsecond",
    "nanosecond",
];
use crate::temporal_instant_difference::ROUNDING_MODES;
use crate::temporal_instant_difference::TEMPORAL_DURATION_FIELDS;
use crate::temporal_instant_format::CALENDAR_NAME_OPTIONS;
const OFFSET_DISPLAY_OPTIONS: [&str; 2] = ["auto", "never"];
const TIME_ZONE_NAME_OPTIONS: [&str; 3] = ["auto", "never", "critical"];
use quench_runtime::units::DECIMAL_RADIX;
use quench_runtime::units::ROUNDING_TIE_FACTOR;

struct ZonedDateTimeStringOptions {
    calendar_name: String,
    fractional_second_digits: Option<usize>,
    offset: String,
    rounding_mode: String,
    smallest_unit: Option<String>,
    time_zone_name: String,
}

struct ZonedDateTimeDifferenceOptions {
    largest: &'static str,
    smallest: &'static str,
    increment: i128,
    rounding_mode: String,
}

struct ZonedDateTimeOptions {
    disambiguation: String,
    offset: String,
    overflow: String,
}

impl Default for ZonedDateTimeOptions {
    fn default() -> Self {
        Self {
            disambiguation: "compatible".into(),
            offset: "reject".into(),
            overflow: "constrain".into(),
        }
    }
}

impl Default for ZonedDateTimeStringOptions {
    fn default() -> Self {
        Self {
            calendar_name: "auto".into(),
            fractional_second_digits: None,
            offset: "auto".into(),
            rounding_mode: "trunc".into(),
            smallest_unit: None,
            time_zone_name: "auto".into(),
        }
    }
}
pub(super) const DISAMBIGUATION_OPTIONS: [&str; 4] = ["compatible", "earlier", "later", "reject"];
const OFFSET_OPTIONS: [&str; 4] = ["prefer", "use", "ignore", "reject"];
const OVERFLOW_OPTIONS: [&str; 2] = ["constrain", "reject"];

const ZONED_DATE_TIME_GETTERS: [(&str, Native); 28] = [
    (
        "epochNanoseconds",
        Native::TemporalZonedDateTimeEpochNanosecondsGetter,
    ),
    (
        "epochMilliseconds",
        Native::TemporalZonedDateTimeEpochMillisecondsGetter,
    ),
    ("timeZoneId", Native::TemporalZonedDateTimeTimeZoneIdGetter),
    ("offset", Native::TemporalZonedDateTimeOffsetGetter),
    (
        "offsetNanoseconds",
        Native::TemporalZonedDateTimeOffsetNanosecondsGetter,
    ),
    ("calendarId", Native::TemporalZonedDateTimeCalendarIdGetter),
    ("year", Native::TemporalZonedDateTimeYearGetter),
    ("month", Native::TemporalZonedDateTimeMonthGetter),
    ("monthCode", Native::TemporalZonedDateTimeMonthCodeGetter),
    ("day", Native::TemporalZonedDateTimeDayGetter),
    ("era", Native::TemporalZonedDateTimeEraGetter),
    ("eraYear", Native::TemporalZonedDateTimeEraYearGetter),
    ("dayOfWeek", Native::TemporalZonedDateTimeDayOfWeekGetter),
    ("dayOfYear", Native::TemporalZonedDateTimeDayOfYearGetter),
    ("weekOfYear", Native::TemporalZonedDateTimeWeekOfYearGetter),
    ("yearOfWeek", Native::TemporalZonedDateTimeYearOfWeekGetter),
    ("daysInWeek", Native::TemporalZonedDateTimeDaysInWeekGetter),
    (
        "daysInMonth",
        Native::TemporalZonedDateTimeDaysInMonthGetter,
    ),
    ("daysInYear", Native::TemporalZonedDateTimeDaysInYearGetter),
    (
        "monthsInYear",
        Native::TemporalZonedDateTimeMonthsInYearGetter,
    ),
    ("inLeapYear", Native::TemporalZonedDateTimeInLeapYearGetter),
    ("hoursInDay", Native::TemporalZonedDateTimeHoursInDayGetter),
    ("hour", Native::TemporalZonedDateTimeHourGetter),
    ("minute", Native::TemporalZonedDateTimeMinuteGetter),
    ("second", Native::TemporalZonedDateTimeSecondGetter),
    (
        "millisecond",
        Native::TemporalZonedDateTimeMillisecondGetter,
    ),
    (
        "microsecond",
        Native::TemporalZonedDateTimeMicrosecondGetter,
    ),
    ("nanosecond", Native::TemporalZonedDateTimeNanosecondGetter),
];
const ZONED_DATE_TIME_METHODS: &[(&str, Native)] = &[
    ("equals", Native::TemporalZonedDateTimeEquals),
    ("with", Native::TemporalZonedDateTimeWith),
    ("withCalendar", Native::TemporalZonedDateTimeWithCalendar),
    ("withPlainTime", Native::TemporalZonedDateTimeWithPlainTime),
    ("withTimeZone", Native::TemporalZonedDateTimeWithTimeZone),
    ("add", Native::TemporalZonedDateTimeAdd),
    ("subtract", Native::TemporalZonedDateTimeSubtract),
    (
        "getTimeZoneTransition",
        Native::TemporalZonedDateTimeGetTimeZoneTransition,
    ),
    ("startOfDay", Native::TemporalZonedDateTimeStartOfDay),
    ("round", Native::TemporalZonedDateTimeRound),
    ("until", Native::TemporalZonedDateTimeUntil),
    ("since", Native::TemporalZonedDateTimeSince),
    ("toInstant", Native::TemporalZonedDateTimeToInstant),
    ("toPlainDate", Native::TemporalZonedDateTimeToPlainDate),
    (
        "toPlainDateTime",
        Native::TemporalZonedDateTimeToPlainDateTime,
    ),
    ("toPlainTime", Native::TemporalZonedDateTimeToPlainTime),
    ("toString", Native::TemporalZonedDateTimeToString),
    (
        "toLocaleString",
        Native::TemporalZonedDateTimeToLocaleString,
    ),
    ("toJSON", Native::TemporalZonedDateTimeToJSON),
    ("valueOf", Native::TemporalZonedDateTimeValueOf),
];

/// The clock getters of a ZonedDateTime, in the order of its hour-to-nanosecond fields.
const ZONED_CLOCK_GETTERS: [Native; 6] = [
    Native::TemporalZonedDateTimeHourGetter,
    Native::TemporalZonedDateTimeMinuteGetter,
    Native::TemporalZonedDateTimeSecondGetter,
    Native::TemporalZonedDateTimeMillisecondGetter,
    Native::TemporalZonedDateTimeMicrosecondGetter,
    Native::TemporalZonedDateTimeNanosecondGetter,
];

fn zoned_iso_date(year: i32, month: i32, day: i32) -> crate::temporal_date::IsoDate {
    crate::temporal_date::IsoDate {
        year,
        month: month as u32,
        day: day as u32,
    }
}

/// A field of a ZonedDateTime.with partial object: absent, a number, or a string.
enum ZonedFieldValue {
    Undefined,
    Number(f64),
    String(String),
}

/// The options of ZonedDateTime.with and whether the options argument is a primitive.
struct ZonedWithOptions {
    disambiguation: String,
    offset_mode: String,
    overflow: String,
    primitive: bool,
}

const ZONED_WITH_FIELD_NAMES: [&str; 13] = [
    "day",
    "era",
    "eraYear",
    "hour",
    "microsecond",
    "millisecond",
    "minute",
    "month",
    "monthCode",
    "nanosecond",
    "offset",
    "second",
    "year",
];

const ZONED_TIME_FIELD_COUNT: usize = 6;

/// The time fields of a ZonedDateTime.with, in the order of ZONED_DATE_TIME_TIME_FIELD_LIMITS.
/// Positions of the calendar and clock fields in a ZonedDateTime field array.
const ZONED_FIELD_YEAR: usize = 0;
const ZONED_FIELD_MONTH: usize = 1;
const ZONED_FIELD_DAY: usize = 2;
const ZONED_FIELD_HOUR: usize = 3;
const ZONED_FIELD_MINUTE: usize = 4;
const ZONED_FIELD_SECOND: usize = 5;
const ZONED_FIELD_MILLISECOND: usize = 6;
const ZONED_FIELD_MICROSECOND: usize = 7;
const ZONED_FIELD_NANOSECOND: usize = 8;

const ZONED_WITH_TIME_FIELD_NAMES: [&str; ZONED_TIME_FIELD_COUNT] = [
    "hour",
    "minute",
    "second",
    "millisecond",
    "microsecond",
    "nanosecond",
];

pub(crate) mod arithmetic;
pub(crate) mod construct;
pub(crate) mod difference;
pub(crate) mod difference_options;
mod format;
pub(crate) mod getters;
pub(crate) mod native;
pub(crate) mod options;
mod parse;
pub(crate) mod property_bag;
pub(crate) mod round;
pub(crate) mod string;
mod units;
pub(crate) mod with;
pub(crate) mod with_fields;
mod zone;

pub(crate) use format::*;
pub(crate) use parse::*;
use round::*;
use units::*;
pub(crate) use zone::*;

#[derive(Clone)]
pub(super) struct ZonedDateTimeRecord {
    pub(super) epoch_nanoseconds: i128,
    pub(super) time_zone: String,
    pub(super) calendar: String,
}

#[derive(Clone, Copy)]
struct IsoZonedDateTimeBase {
    date: crate::temporal_date::IsoDate,
    time: [u32; 6],
    date_only: bool,
    offset_nanoseconds: Option<i128>,
    offset_minute_precision: bool,
    time_zone_offset_syntax: bool,
    z_designator: bool,
    leap_second: bool,
}

struct ParsedZonedDateTimeString {
    time_zone: String,
    calendar: String,
    local: IsoZonedDateTimeBase,
}
