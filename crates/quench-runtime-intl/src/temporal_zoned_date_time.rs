use crate::intl_prelude::*;
const ZERO_OFFSET_TIME_ZONES: [&str; 5] = ["UTC", "+00", "-00", "+00:00", "-00:00"];
use chrono::{Datelike, Duration, Offset, TimeZone, Timelike, Utc};

pub(super) const MAX_EPOCH_NANOSECONDS: i128 = 8_640_000_000_000_000_000_000;
use quench_runtime::units::{
    NANOSECONDS_PER_DAY, NANOSECONDS_PER_HOUR, NANOSECONDS_PER_MINUTE, NANOSECONDS_PER_SECOND,
};
const OFFSET_MATCH_TOLERANCE_NANOSECONDS: i128 = 30 * NANOSECONDS_PER_SECOND;
const START_OF_DAY_SEARCH_LIMIT_MINUTES: i64 = 180;
const SKIPPED_START_OF_DAY_SEARCH_LIMIT_DAYS: usize = 4;
const NANOSECOND: i128 = 1;
const MIN_ROUNDING_INCREMENT: i128 = NANOSECOND;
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
const TIME_ZONE_TRANSITION_SEARCH_LIMIT: usize = 200_000;
use crate::option_read::{read_option, read_string_option};
use crate::temporal_difference_options::{DEFAULT_ROUNDING_MODE, DifferenceOptions};
use crate::temporal_instant_difference::TEMPORAL_DURATION_FIELDS;
use crate::temporal_instant_format::CALENDAR_NAME_OPTIONS;
use quench_temporal::{OptionEnum, Overflow, RoundingMode, StringUnit, TemporalUnit};
const OFFSET_DISPLAY_OPTIONS: [&str; 2] = ["auto", "never"];
const TIME_ZONE_NAME_OPTIONS: [&str; 3] = ["auto", "never", "critical"];
use quench_runtime::units::DECIMAL_RADIX;
use quench_runtime::units::ROUNDING_TIE_FACTOR;

struct ZonedDateTimeStringOptions {
    calendar_name: String,
    fractional_second_digits: Option<usize>,
    offset: String,
    rounding_mode: RoundingMode,
    smallest_unit: Option<StringUnit>,
    time_zone_name: String,
}

struct ZonedDateTimeOptions {
    disambiguation: String,
    offset: String,
    overflow: Overflow,
}

impl Default for ZonedDateTimeOptions {
    fn default() -> Self {
        Self {
            disambiguation: "compatible".into(),
            offset: "reject".into(),
            overflow: Overflow::Constrain,
        }
    }
}

impl Default for ZonedDateTimeStringOptions {
    fn default() -> Self {
        Self {
            calendar_name: "auto".into(),
            fractional_second_digits: None,
            offset: "auto".into(),
            rounding_mode: RoundingMode::Trunc,
            smallest_unit: None,
            time_zone_name: "auto".into(),
        }
    }
}
pub(super) const DISAMBIGUATION_OPTIONS: [&str; 4] = ["compatible", "earlier", "later", "reject"];
const OFFSET_OPTIONS: [&str; 4] = ["prefer", "use", "ignore", "reject"];

const ZONED_DATE_TIME_GETTERS: [(quench_runtime::bytecode::Atom, Native); 28] = [
    (quench_runtime::static_atom!("epochNanoseconds"),
        Native::TemporalZonedDateTimeEpochNanosecondsGetter,
    ),
    (quench_runtime::static_atom!("epochMilliseconds"),
        Native::TemporalZonedDateTimeEpochMillisecondsGetter,
    ),
    (quench_runtime::static_atom!("timeZoneId"), Native::TemporalZonedDateTimeTimeZoneIdGetter),
    (quench_runtime::static_atom!("offset"), Native::TemporalZonedDateTimeOffsetGetter),
    (quench_runtime::static_atom!("offsetNanoseconds"),
        Native::TemporalZonedDateTimeOffsetNanosecondsGetter,
    ),
    (quench_runtime::static_atom!("calendarId"), Native::TemporalZonedDateTimeCalendarIdGetter),
    (quench_runtime::static_atom!("year"), Native::TemporalZonedDateTimeYearGetter),
    (quench_runtime::static_atom!("month"), Native::TemporalZonedDateTimeMonthGetter),
    (quench_runtime::static_atom!("monthCode"), Native::TemporalZonedDateTimeMonthCodeGetter),
    (quench_runtime::static_atom!("day"), Native::TemporalZonedDateTimeDayGetter),
    (quench_runtime::static_atom!("era"), Native::TemporalZonedDateTimeEraGetter),
    (quench_runtime::static_atom!("eraYear"), Native::TemporalZonedDateTimeEraYearGetter),
    (quench_runtime::static_atom!("dayOfWeek"), Native::TemporalZonedDateTimeDayOfWeekGetter),
    (quench_runtime::static_atom!("dayOfYear"), Native::TemporalZonedDateTimeDayOfYearGetter),
    (quench_runtime::static_atom!("weekOfYear"), Native::TemporalZonedDateTimeWeekOfYearGetter),
    (quench_runtime::static_atom!("yearOfWeek"), Native::TemporalZonedDateTimeYearOfWeekGetter),
    (quench_runtime::static_atom!("daysInWeek"), Native::TemporalZonedDateTimeDaysInWeekGetter),
    (quench_runtime::static_atom!("daysInMonth"),
        Native::TemporalZonedDateTimeDaysInMonthGetter,
    ),
    (quench_runtime::static_atom!("daysInYear"), Native::TemporalZonedDateTimeDaysInYearGetter),
    (quench_runtime::static_atom!("monthsInYear"),
        Native::TemporalZonedDateTimeMonthsInYearGetter,
    ),
    (quench_runtime::static_atom!("inLeapYear"), Native::TemporalZonedDateTimeInLeapYearGetter),
    (quench_runtime::static_atom!("hoursInDay"), Native::TemporalZonedDateTimeHoursInDayGetter),
    (quench_runtime::static_atom!("hour"), Native::TemporalZonedDateTimeHourGetter),
    (quench_runtime::static_atom!("minute"), Native::TemporalZonedDateTimeMinuteGetter),
    (quench_runtime::static_atom!("second"), Native::TemporalZonedDateTimeSecondGetter),
    (quench_runtime::static_atom!("millisecond"),
        Native::TemporalZonedDateTimeMillisecondGetter,
    ),
    (quench_runtime::static_atom!("microsecond"),
        Native::TemporalZonedDateTimeMicrosecondGetter,
    ),
    (quench_runtime::static_atom!("nanosecond"), Native::TemporalZonedDateTimeNanosecondGetter),
];
const ZONED_DATE_TIME_METHODS: &[(quench_runtime::bytecode::Atom, Native)] = &[
    (quench_runtime::static_atom!("equals"), Native::TemporalZonedDateTimeEquals),
    (quench_runtime::static_atom!("with"), Native::TemporalZonedDateTimeWith),
    (quench_runtime::static_atom!("withCalendar"), Native::TemporalZonedDateTimeWithCalendar),
    (quench_runtime::static_atom!("withPlainTime"), Native::TemporalZonedDateTimeWithPlainTime),
    (quench_runtime::static_atom!("withTimeZone"), Native::TemporalZonedDateTimeWithTimeZone),
    (quench_runtime::static_atom!("add"), Native::TemporalZonedDateTimeAdd),
    (quench_runtime::static_atom!("subtract"), Native::TemporalZonedDateTimeSubtract),
    (quench_runtime::static_atom!("getTimeZoneTransition"),
        Native::TemporalZonedDateTimeGetTimeZoneTransition,
    ),
    (quench_runtime::static_atom!("startOfDay"), Native::TemporalZonedDateTimeStartOfDay),
    (quench_runtime::static_atom!("round"), Native::TemporalZonedDateTimeRound),
    (quench_runtime::static_atom!("until"), Native::TemporalZonedDateTimeUntil),
    (quench_runtime::static_atom!("since"), Native::TemporalZonedDateTimeSince),
    (quench_runtime::static_atom!("toInstant"), Native::TemporalZonedDateTimeToInstant),
    (quench_runtime::static_atom!("toPlainDate"), Native::TemporalZonedDateTimeToPlainDate),
    (quench_runtime::static_atom!("toPlainDateTime"),
        Native::TemporalZonedDateTimeToPlainDateTime,
    ),
    (quench_runtime::static_atom!("toPlainTime"), Native::TemporalZonedDateTimeToPlainTime),
    (quench_runtime::static_atom!("toString"), Native::TemporalZonedDateTimeToString),
    (quench_runtime::static_atom!("toLocaleString"),
        Native::TemporalZonedDateTimeToLocaleString,
    ),
    (quench_runtime::static_atom!("toJSON"), Native::TemporalZonedDateTimeToJSON),
    (quench_runtime::static_atom!("valueOf"), Native::TemporalZonedDateTimeValueOf),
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
    overflow: Overflow,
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
pub(crate) mod with;
pub(crate) mod with_fields;
mod zone;

pub(crate) use format::*;
pub(crate) use parse::*;
use round::*;
pub(crate) use zone::*;

#[derive(Clone)]
pub(super) struct ZonedDateTimeRecord {
    pub(super) epoch_nanoseconds: i128,
    pub(super) time_zone: String,
    pub(super) calendar: CalendarId,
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
    calendar: CalendarId,
    local: IsoZonedDateTimeBase,
}
