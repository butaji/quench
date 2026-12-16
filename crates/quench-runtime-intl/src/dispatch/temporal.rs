//! The Temporal natives, grouped by the value family each one serves. Each family's handler matches
//! every member of its family.

use crate::intl_prelude::*;
use crate::temporal::ClockGettersVm;
use quench_runtime::native_family;
use quench_temporal::{Arithmetic, DifferenceDirection};

/// The four week-based calendar getters, as one group of rows; each family names its own natives.
macro_rules! week_rows {
    ($family:ident: $day_of_week:ident, $day_of_year:ident, $week_of_year:ident, $year_of_week:ident) => {
        &[
            ($family::$day_of_week, CalendarGetter::DayOfWeek),
            ($family::$day_of_year, CalendarGetter::DayOfYear),
            ($family::$week_of_year, CalendarGetter::WeekOfYear),
            ($family::$year_of_week, CalendarGetter::YearOfWeek),
        ]
    };
}

/// The four month-and-year length getters, as one group of rows.
macro_rules! span_rows {
    ($family:ident: $days_in_month:ident, $days_in_year:ident, $months_in_year:ident, $in_leap_year:ident) => {
        &[
            ($family::$days_in_month, CalendarGetter::DaysInMonth),
            ($family::$days_in_year, CalendarGetter::DaysInYear),
            ($family::$months_in_year, CalendarGetter::MonthsInYear),
            ($family::$in_leap_year, CalendarGetter::InLeapYear),
        ]
    };
}

/// The six wall-clock getters, as one group of rows.
macro_rules! clock_rows {
    ($family:ident: $hour:ident, $minute:ident, $second:ident, $millisecond:ident, $microsecond:ident, $nanosecond:ident) => {
        &[
            ($family::$hour, ClockField::Hour),
            ($family::$minute, ClockField::Minute),
            ($family::$second, ClockField::Second),
            ($family::$millisecond, ClockField::Millisecond),
            ($family::$microsecond, ClockField::Microsecond),
            ($family::$nanosecond, ClockField::Nanosecond),
        ]
    };
}

// Duration: the methods and the field getters.
native_family! {
    pub(crate) DurationNative {
        Duration => TemporalDuration,
        DurationFrom => TemporalDurationFrom,
        DurationCompare => TemporalDurationCompare,
        DurationAdd => TemporalDurationAdd,
        DurationSubtract => TemporalDurationSubtract,
        DurationWith => TemporalDurationWith,
        DurationAbs => TemporalDurationAbs,
        DurationNegated => TemporalDurationNegated,
        DurationTotal => TemporalDurationTotal,
        DurationRound => TemporalDurationRound,
        DurationToString => TemporalDurationToString,
        DurationToJSON => TemporalDurationToJSON,
        DurationValueOf => TemporalDurationValueOf,
        DurationYearsGetter => TemporalDurationYearsGetter,
        DurationMonthsGetter => TemporalDurationMonthsGetter,
        DurationWeeksGetter => TemporalDurationWeeksGetter,
        DurationDaysGetter => TemporalDurationDaysGetter,
        DurationHoursGetter => TemporalDurationHoursGetter,
        DurationMinutesGetter => TemporalDurationMinutesGetter,
        DurationSecondsGetter => TemporalDurationSecondsGetter,
        DurationMillisecondsGetter => TemporalDurationMillisecondsGetter,
        DurationMicrosecondsGetter => TemporalDurationMicrosecondsGetter,
        DurationNanosecondsGetter => TemporalDurationNanosecondsGetter,
        DurationSignGetter => TemporalDurationSignGetter,
        DurationBlankGetter => TemporalDurationBlankGetter,
    }
}

// PlainDate: the constructor, statics and the field getters.
native_family! {
    pub(crate) PlainDateNative {
        Date => TemporalPlainDate,
        DateFrom => TemporalPlainDateFrom,
        DateCompare => TemporalPlainDateCompare,
        DateCalendarIdGetter => TemporalPlainDateCalendarIdGetter,
        DateYearGetter => TemporalPlainDateYearGetter,
        DateMonthGetter => TemporalPlainDateMonthGetter,
        DateMonthCodeGetter => TemporalPlainDateMonthCodeGetter,
        DateDayGetter => TemporalPlainDateDayGetter,
        DateEraGetter => TemporalPlainDateEraGetter,
        DateEraYearGetter => TemporalPlainDateEraYearGetter,
        DateDayOfWeekGetter => TemporalPlainDateDayOfWeekGetter,
        DateDayOfYearGetter => TemporalPlainDateDayOfYearGetter,
        DateWeekOfYearGetter => TemporalPlainDateWeekOfYearGetter,
        DateYearOfWeekGetter => TemporalPlainDateYearOfWeekGetter,
        DateDaysInWeekGetter => TemporalPlainDateDaysInWeekGetter,
        DateDaysInMonthGetter => TemporalPlainDateDaysInMonthGetter,
        DateDaysInYearGetter => TemporalPlainDateDaysInYearGetter,
        DateMonthsInYearGetter => TemporalPlainDateMonthsInYearGetter,
        DateInLeapYearGetter => TemporalPlainDateInLeapYearGetter,
    }
}

// PlainDate: string and conversion methods.
native_family! {
    pub(crate) PlainDateConversionNative {
        ToString => TemporalPlainDateToString,
        ToJSON => TemporalPlainDateToJSON,
        ToLocaleString => TemporalPlainDateToLocaleString,
        ToPlainDateTime => TemporalPlainDateToPlainDateTime,
        ToPlainMonthDay => TemporalPlainDateToPlainMonthDay,
        ToPlainYearMonth => TemporalPlainDateToPlainYearMonth,
        ToZonedDateTime => TemporalPlainDateToZonedDateTime,
        Equals => TemporalPlainDateEquals,
        With => TemporalPlainDateWith,
    }
}

// PlainDate: calendar, arithmetic and difference methods.
native_family! {
    pub(crate) PlainDateMoreNative {
        WithCalendar => TemporalPlainDateWithCalendar,
        ValueOf => TemporalPlainDateValueOf,
        Add => TemporalPlainDateAdd,
        Subtract => TemporalPlainDateSubtract,
        Until => TemporalPlainDateUntil,
        Since => TemporalPlainDateSince,
    }
}

// PlainDateTime: the constructor, statics and the main methods.
native_family! {
    pub(crate) PlainDateTimeNative {
        Time => TemporalPlainDateTime,
        TimeFrom => TemporalPlainDateTimeFrom,
        TimeCompare => TemporalPlainDateTimeCompare,
        TimeAdd => TemporalPlainDateTimeAdd,
        TimeSubtract => TemporalPlainDateTimeSubtract,
        TimeRound => TemporalPlainDateTimeRound,
        TimeUntil => TemporalPlainDateTimeUntil,
        TimeSince => TemporalPlainDateTimeSince,
    }
}

// PlainDateTime: the string, conversion and with methods.
native_family! {
    pub(crate) PlainDateTimeMethodNative {
        TimeToString => TemporalPlainDateTimeToString,
        TimeToJSON => TemporalPlainDateTimeToJSON,
        TimeToPlainDate => TemporalPlainDateTimeToPlainDate,
        TimeToPlainTime => TemporalPlainDateTimeToPlainTime,
        TimeValueOf => TemporalPlainDateTimeValueOf,
        TimeToZonedDateTime => TemporalPlainDateTimeToZonedDateTime,
        TimeWith => TemporalPlainDateTimeWith,
        TimeWithCalendar => TemporalPlainDateTimeWithCalendar,
        TimeWithPlainTime => TemporalPlainDateTimeWithPlainTime,
    }
}

// PlainDateTime: the calendar field getters.
native_family! {
    pub(crate) PlainDateTimeFieldNative {
        CalendarId => TemporalPlainDateTimeCalendarIdGetter,
        Year => TemporalPlainDateTimeYearGetter,
        Month => TemporalPlainDateTimeMonthGetter,
        MonthCode => TemporalPlainDateTimeMonthCodeGetter,
        Day => TemporalPlainDateTimeDayGetter,
        Era => TemporalPlainDateTimeEraGetter,
        EraYear => TemporalPlainDateTimeEraYearGetter,
        DayOfWeek => TemporalPlainDateTimeDayOfWeekGetter,
        DayOfYear => TemporalPlainDateTimeDayOfYearGetter,
        WeekOfYear => TemporalPlainDateTimeWeekOfYearGetter,
        YearOfWeek => TemporalPlainDateTimeYearOfWeekGetter,
    }
}

// PlainDateTime: the time field getters and equality.
native_family! {
    pub(crate) PlainDateTimeMoreNative {
        DaysInWeekGetter => TemporalPlainDateTimeDaysInWeekGetter,
        DaysInMonthGetter => TemporalPlainDateTimeDaysInMonthGetter,
        DaysInYearGetter => TemporalPlainDateTimeDaysInYearGetter,
        MonthsInYearGetter => TemporalPlainDateTimeMonthsInYearGetter,
        InLeapYearGetter => TemporalPlainDateTimeInLeapYearGetter,
        HourGetter => TemporalPlainDateTimeHourGetter,
        MinuteGetter => TemporalPlainDateTimeMinuteGetter,
        SecondGetter => TemporalPlainDateTimeSecondGetter,
        MillisecondGetter => TemporalPlainDateTimeMillisecondGetter,
        MicrosecondGetter => TemporalPlainDateTimeMicrosecondGetter,
        NanosecondGetter => TemporalPlainDateTimeNanosecondGetter,
        Equals => TemporalPlainDateTimeEquals,
    }
}

// PlainTime: the constructor, statics and methods.
native_family! {
    pub(crate) PlainTimeNative {
        Time => TemporalPlainTime,
        TimeFrom => TemporalPlainTimeFrom,
        TimeCompare => TemporalPlainTimeCompare,
        TimeAdd => TemporalPlainTimeAdd,
        TimeSubtract => TemporalPlainTimeSubtract,
        TimeEquals => TemporalPlainTimeEquals,
        TimeHourGetter => TemporalPlainTimeHourGetter,
        TimeMinuteGetter => TemporalPlainTimeMinuteGetter,
        TimeSecondGetter => TemporalPlainTimeSecondGetter,
        TimeMillisecondGetter => TemporalPlainTimeMillisecondGetter,
        TimeMicrosecondGetter => TemporalPlainTimeMicrosecondGetter,
        TimeNanosecondGetter => TemporalPlainTimeNanosecondGetter,
        TimeValueOf => TemporalPlainTimeValueOf,
        TimeRound => TemporalPlainTimeRound,
        TimeUntil => TemporalPlainTimeUntil,
        TimeSince => TemporalPlainTimeSince,
        TimeToString => TemporalPlainTimeToString,
        TimeToJSON => TemporalPlainTimeToJSON,
        TimeWith => TemporalPlainTimeWith,
    }
}

// PlainMonthDay and PlainYearMonth: the statics, getters and equality.
native_family! {
    pub(crate) CalendarProjectionNative {
        MonthDay => TemporalPlainMonthDay,
        MonthDayFrom => TemporalPlainMonthDayFrom,
        MonthDayCompare => TemporalPlainMonthDayCompare,
        MonthDayCalendarIdGetter => TemporalPlainMonthDayCalendarIdGetter,
        MonthDayDayGetter => TemporalPlainMonthDayDayGetter,
        MonthDayMonthCodeGetter => TemporalPlainMonthDayMonthCodeGetter,
        MonthDayEquals => TemporalPlainMonthDayEquals,
        MonthDayToPlainDate => TemporalPlainMonthDayToPlainDate,
        MonthDayWith => TemporalPlainMonthDayWith,
        MonthDayValueOf => TemporalPlainMonthDayValueOf,
        YearMonth => TemporalPlainYearMonth,
        YearMonthFrom => TemporalPlainYearMonthFrom,
        YearMonthCompare => TemporalPlainYearMonthCompare,
        YearMonthCalendarIdGetter => TemporalPlainYearMonthCalendarIdGetter,
        YearMonthYearGetter => TemporalPlainYearMonthYearGetter,
        YearMonthMonthGetter => TemporalPlainYearMonthMonthGetter,
        YearMonthMonthCodeGetter => TemporalPlainYearMonthMonthCodeGetter,
        YearMonthEraGetter => TemporalPlainYearMonthEraGetter,
        YearMonthEraYearGetter => TemporalPlainYearMonthEraYearGetter,
        YearMonthReferenceISODayGetter => TemporalPlainYearMonthReferenceISODayGetter,
        YearMonthDaysInMonthGetter => TemporalPlainYearMonthDaysInMonthGetter,
        YearMonthDaysInYearGetter => TemporalPlainYearMonthDaysInYearGetter,
        YearMonthMonthsInYearGetter => TemporalPlainYearMonthMonthsInYearGetter,
        YearMonthInLeapYearGetter => TemporalPlainYearMonthInLeapYearGetter,
        YearMonthEquals => TemporalPlainYearMonthEquals,
    }
}

// PlainYearMonth: arithmetic and difference.
native_family! {
    pub(crate) CalendarProjectionArithmeticNative {
        Add => TemporalPlainYearMonthAdd,
        Subtract => TemporalPlainYearMonthSubtract,
        Until => TemporalPlainYearMonthUntil,
    }
}

// PlainYearMonth: the remaining methods.
native_family! {
    pub(crate) CalendarProjectionMoreNative {
        Since => TemporalPlainYearMonthSince,
        With => TemporalPlainYearMonthWith,
        ValueOf => TemporalPlainYearMonthValueOf,
        ToPlainDate => TemporalPlainYearMonthToPlainDate,
    }
}

// ZonedDateTime: the constructor, statics and the main methods.
native_family! {
    pub(crate) ZonedDateTimeNative {
        Time => TemporalZonedDateTime,
        TimeFrom => TemporalZonedDateTimeFrom,
        TimeCompare => TemporalZonedDateTimeCompare,
        TimeEquals => TemporalZonedDateTimeEquals,
        TimeWith => TemporalZonedDateTimeWith,
        TimeWithTimeZone => TemporalZonedDateTimeWithTimeZone,
        TimeWithCalendar => TemporalZonedDateTimeWithCalendar,
        TimeWithPlainTime => TemporalZonedDateTimeWithPlainTime,
        TimeToInstant => TemporalZonedDateTimeToInstant,
        TimeToPlainDate => TemporalZonedDateTimeToPlainDate,
        TimeToPlainDateTime => TemporalZonedDateTimeToPlainDateTime,
        TimeToPlainTime => TemporalZonedDateTimeToPlainTime,
        TimeValueOf => TemporalZonedDateTimeValueOf,
        TimeAdd => TemporalZonedDateTimeAdd,
        TimeSubtract => TemporalZonedDateTimeSubtract,
        TimeGetTimeZoneTransition => TemporalZonedDateTimeGetTimeZoneTransition,
        TimeStartOfDay => TemporalZonedDateTimeStartOfDay,
        TimeRound => TemporalZonedDateTimeRound,
        TimeUntil => TemporalZonedDateTimeUntil,
        TimeSince => TemporalZonedDateTimeSince,
        TimeToString => TemporalZonedDateTimeToString,
        TimeToJSON => TemporalZonedDateTimeToJSON,
        TimeToLocaleString => TemporalZonedDateTimeToLocaleString,
    }
}

// ZonedDateTime: the first field getters.
native_family! {
    pub(crate) ZonedDateTimeFieldNative {
        EpochNanoseconds => TemporalZonedDateTimeEpochNanosecondsGetter,
        TimeZoneId => TemporalZonedDateTimeTimeZoneIdGetter,
        CalendarId => TemporalZonedDateTimeCalendarIdGetter,
        Year => TemporalZonedDateTimeYearGetter,
        Month => TemporalZonedDateTimeMonthGetter,
    }
}

// ZonedDateTime: the remaining field and offset getters.
native_family! {
    pub(crate) ZonedDateTimeMoreNative {
        MonthCode => TemporalZonedDateTimeMonthCodeGetter,
        Day => TemporalZonedDateTimeDayGetter,
        Hour => TemporalZonedDateTimeHourGetter,
        Minute => TemporalZonedDateTimeMinuteGetter,
        Second => TemporalZonedDateTimeSecondGetter,
        Millisecond => TemporalZonedDateTimeMillisecondGetter,
        Microsecond => TemporalZonedDateTimeMicrosecondGetter,
        Nanosecond => TemporalZonedDateTimeNanosecondGetter,
        Era => TemporalZonedDateTimeEraGetter,
        EraYear => TemporalZonedDateTimeEraYearGetter,
        DayOfWeek => TemporalZonedDateTimeDayOfWeekGetter,
        DayOfYear => TemporalZonedDateTimeDayOfYearGetter,
        WeekOfYear => TemporalZonedDateTimeWeekOfYearGetter,
        YearOfWeek => TemporalZonedDateTimeYearOfWeekGetter,
        DaysInWeek => TemporalZonedDateTimeDaysInWeekGetter,
        DaysInMonth => TemporalZonedDateTimeDaysInMonthGetter,
        DaysInYear => TemporalZonedDateTimeDaysInYearGetter,
        MonthsInYear => TemporalZonedDateTimeMonthsInYearGetter,
        InLeapYear => TemporalZonedDateTimeInLeapYearGetter,
        EpochMilliseconds => TemporalZonedDateTimeEpochMillisecondsGetter,
        HoursInDay => TemporalZonedDateTimeHoursInDayGetter,
        Offset => TemporalZonedDateTimeOffsetGetter,
        OffsetNanoseconds => TemporalZonedDateTimeOffsetNanosecondsGetter,
    }
}

// Instant: the constructor, statics and methods.
native_family! {
    pub(crate) InstantNative {
        Instant => TemporalInstant,
        InstantFrom => TemporalInstantFrom,
        InstantCompare => TemporalInstantCompare,
        InstantFromEpochMilliseconds => TemporalInstantFromEpochMilliseconds,
        InstantFromEpochNanoseconds => TemporalInstantFromEpochNanoseconds,
        InstantEpochNanosecondsGetter => TemporalInstantEpochNanosecondsGetter,
        InstantEpochMillisecondsGetter => TemporalInstantEpochMillisecondsGetter,
        InstantToString => TemporalInstantToString,
        InstantToJSON => TemporalInstantToJSON,
        InstantValueOf => TemporalInstantValueOf,
        InstantEquals => TemporalInstantEquals,
        InstantAdd => TemporalInstantAdd,
        InstantSubtract => TemporalInstantSubtract,
        InstantRound => TemporalInstantRound,
        InstantSince => TemporalInstantSince,
        InstantUntil => TemporalInstantUntil,
        InstantToZonedDateTimeISO => TemporalInstantToZonedDateTimeISO,
    }
}

// Temporal.Now: the clock reads.
native_family! {
    pub(crate) NowNative {
        Instant => TemporalNowInstant,
        PlainDateISO => TemporalNowPlainDateISO,
        PlainDateTimeISO => TemporalNowPlainDateTimeISO,
        PlainTimeISO => TemporalNowPlainTimeISO,
        TimeZoneId => TemporalNowTimeZoneId,
        ZonedDateTimeISO => TemporalNowZonedDateTimeISO,
    }
}

// PlainMonthDay and PlainYearMonth: the string conversions.
native_family! {
    pub(crate) ProjectionStringNative {
        MonthDayToString => TemporalPlainMonthDayToString,
        MonthDayToJSON => TemporalPlainMonthDayToJSON,
        MonthDayToLocaleString => TemporalPlainMonthDayToLocaleString,
        YearMonthToString => TemporalPlainYearMonthToString,
        YearMonthToJSON => TemporalPlainYearMonthToJSON,
        YearMonthToLocaleString => TemporalPlainYearMonthToLocaleString,
    }
}

// The getter rows of each family. A group shared by several families is written once, in its macro,
// and referenced by each of them; the lookups are `getter_row` and `known_getter`.
const PLAIN_DATE_CALENDAR_ROWS: &[&[(PlainDateNative, CalendarGetter)]] = &[
    &[
        (PlainDateNative::DateCalendarIdGetter, CalendarGetter::CalendarId),
        (PlainDateNative::DateYearGetter, CalendarGetter::Year),
        (PlainDateNative::DateMonthGetter, CalendarGetter::Month),
        (PlainDateNative::DateMonthCodeGetter, CalendarGetter::MonthCode),
        (PlainDateNative::DateDayGetter, CalendarGetter::Day),
        (PlainDateNative::DateEraGetter, CalendarGetter::Era),
        (PlainDateNative::DateEraYearGetter, CalendarGetter::EraYear),
        (PlainDateNative::DateDaysInWeekGetter, CalendarGetter::DaysInWeek),
    ],
    week_rows!(PlainDateNative: DateDayOfWeekGetter, DateDayOfYearGetter, DateWeekOfYearGetter, DateYearOfWeekGetter),
    span_rows!(PlainDateNative: DateDaysInMonthGetter, DateDaysInYearGetter, DateMonthsInYearGetter, DateInLeapYearGetter),
];

const PLAIN_DATE_TIME_FIELD_ROWS: &[&[(PlainDateTimeFieldNative, CalendarGetter)]] = &[
    &[
        (PlainDateTimeFieldNative::CalendarId, CalendarGetter::CalendarId),
        (PlainDateTimeFieldNative::Year, CalendarGetter::Year),
        (PlainDateTimeFieldNative::Month, CalendarGetter::Month),
        (PlainDateTimeFieldNative::MonthCode, CalendarGetter::MonthCode),
        (PlainDateTimeFieldNative::Day, CalendarGetter::Day),
        (PlainDateTimeFieldNative::Era, CalendarGetter::Era),
        (PlainDateTimeFieldNative::EraYear, CalendarGetter::EraYear),
    ],
    week_rows!(PlainDateTimeFieldNative: DayOfWeek, DayOfYear, WeekOfYear, YearOfWeek),
];

const PLAIN_DATE_TIME_MORE_CALENDAR_ROWS: &[&[(PlainDateTimeMoreNative, CalendarGetter)]] = &[
    &[(PlainDateTimeMoreNative::DaysInWeekGetter, CalendarGetter::DaysInWeek)],
    span_rows!(PlainDateTimeMoreNative: DaysInMonthGetter, DaysInYearGetter, MonthsInYearGetter, InLeapYearGetter),
];

const PLAIN_DATE_TIME_CLOCK_ROWS: &[&[(PlainDateTimeMoreNative, ClockField)]] = &[clock_rows!(
    PlainDateTimeMoreNative: HourGetter, MinuteGetter, SecondGetter, MillisecondGetter, MicrosecondGetter, NanosecondGetter
)];

const PLAIN_TIME_CLOCK_ROWS: &[&[(PlainTimeNative, ClockField)]] = &[clock_rows!(
    PlainTimeNative: TimeHourGetter, TimeMinuteGetter, TimeSecondGetter, TimeMillisecondGetter, TimeMicrosecondGetter, TimeNanosecondGetter
)];

const ZONED_FIELD_ROWS: &[&[(ZonedDateTimeFieldNative, CalendarGetter)]] = &[&[
    (ZonedDateTimeFieldNative::CalendarId, CalendarGetter::CalendarId),
    (ZonedDateTimeFieldNative::Year, CalendarGetter::Year),
    (ZonedDateTimeFieldNative::Month, CalendarGetter::Month),
]];

const ZONED_MORE_CALENDAR_ROWS: &[&[(ZonedDateTimeMoreNative, CalendarGetter)]] = &[
    &[
        (ZonedDateTimeMoreNative::MonthCode, CalendarGetter::MonthCode),
        (ZonedDateTimeMoreNative::Day, CalendarGetter::Day),
        (ZonedDateTimeMoreNative::Era, CalendarGetter::Era),
        (ZonedDateTimeMoreNative::EraYear, CalendarGetter::EraYear),
        (ZonedDateTimeMoreNative::DaysInWeek, CalendarGetter::DaysInWeek),
    ],
    week_rows!(ZonedDateTimeMoreNative: DayOfWeek, DayOfYear, WeekOfYear, YearOfWeek),
    span_rows!(ZonedDateTimeMoreNative: DaysInMonth, DaysInYear, MonthsInYear, InLeapYear),
];

const ZONED_MORE_CLOCK_ROWS: &[&[(ZonedDateTimeMoreNative, ClockField)]] = &[clock_rows!(
    ZonedDateTimeMoreNative: Hour, Minute, Second, Millisecond, Microsecond, Nanosecond
)];

const PLAIN_YEAR_MONTH_CALENDAR_ROWS: &[&[(CalendarProjectionNative, CalendarGetter)]] = &[
    &[
        (CalendarProjectionNative::YearMonthCalendarIdGetter, CalendarGetter::CalendarId),
        (CalendarProjectionNative::YearMonthYearGetter, CalendarGetter::Year),
        (CalendarProjectionNative::YearMonthMonthGetter, CalendarGetter::Month),
        (CalendarProjectionNative::YearMonthMonthCodeGetter, CalendarGetter::MonthCode),
        (CalendarProjectionNative::YearMonthEraGetter, CalendarGetter::Era),
        (CalendarProjectionNative::YearMonthEraYearGetter, CalendarGetter::EraYear),
    ],
    span_rows!(CalendarProjectionNative: YearMonthDaysInMonthGetter, YearMonthDaysInYearGetter, YearMonthMonthsInYearGetter, YearMonthInLeapYearGetter),
];

pub(crate) mod date;
pub(crate) mod date_time;
pub(crate) mod time;
pub(crate) mod calendar;
pub(crate) mod zoned;
