//! The Temporal natives, grouped by the value family each one serves. Each family's handler matches
//! every member of its family.

use crate::intl_prelude::*;
use quench_runtime::native_family;

/// Duration: the methods and the field getters.
native_family! {
    pub(crate) DurationNative {
        TemporalDuration => TemporalDuration,
        TemporalDurationFrom => TemporalDurationFrom,
        TemporalDurationCompare => TemporalDurationCompare,
        TemporalDurationAdd => TemporalDurationAdd,
        TemporalDurationSubtract => TemporalDurationSubtract,
        TemporalDurationWith => TemporalDurationWith,
        TemporalDurationAbs => TemporalDurationAbs,
        TemporalDurationNegated => TemporalDurationNegated,
        TemporalDurationTotal => TemporalDurationTotal,
        TemporalDurationRound => TemporalDurationRound,
        TemporalDurationToString => TemporalDurationToString,
        TemporalDurationToJSON => TemporalDurationToJSON,
        TemporalDurationValueOf => TemporalDurationValueOf,
        TemporalDurationYearsGetter => TemporalDurationYearsGetter,
        TemporalDurationMonthsGetter => TemporalDurationMonthsGetter,
        TemporalDurationWeeksGetter => TemporalDurationWeeksGetter,
        TemporalDurationDaysGetter => TemporalDurationDaysGetter,
        TemporalDurationHoursGetter => TemporalDurationHoursGetter,
        TemporalDurationMinutesGetter => TemporalDurationMinutesGetter,
        TemporalDurationSecondsGetter => TemporalDurationSecondsGetter,
        TemporalDurationMillisecondsGetter => TemporalDurationMillisecondsGetter,
        TemporalDurationMicrosecondsGetter => TemporalDurationMicrosecondsGetter,
        TemporalDurationNanosecondsGetter => TemporalDurationNanosecondsGetter,
        TemporalDurationSignGetter => TemporalDurationSignGetter,
        TemporalDurationBlankGetter => TemporalDurationBlankGetter,
    }
}

/// PlainDate: the constructor, statics and the field getters.
native_family! {
    pub(crate) PlainDateNative {
        TemporalPlainDate => TemporalPlainDate,
        TemporalPlainDateFrom => TemporalPlainDateFrom,
        TemporalPlainDateCompare => TemporalPlainDateCompare,
        TemporalPlainDateCalendarIdGetter => TemporalPlainDateCalendarIdGetter,
        TemporalPlainDateYearGetter => TemporalPlainDateYearGetter,
        TemporalPlainDateMonthGetter => TemporalPlainDateMonthGetter,
        TemporalPlainDateMonthCodeGetter => TemporalPlainDateMonthCodeGetter,
        TemporalPlainDateDayGetter => TemporalPlainDateDayGetter,
        TemporalPlainDateEraGetter => TemporalPlainDateEraGetter,
        TemporalPlainDateEraYearGetter => TemporalPlainDateEraYearGetter,
        TemporalPlainDateDayOfWeekGetter => TemporalPlainDateDayOfWeekGetter,
        TemporalPlainDateDayOfYearGetter => TemporalPlainDateDayOfYearGetter,
        TemporalPlainDateWeekOfYearGetter => TemporalPlainDateWeekOfYearGetter,
        TemporalPlainDateYearOfWeekGetter => TemporalPlainDateYearOfWeekGetter,
        TemporalPlainDateDaysInWeekGetter => TemporalPlainDateDaysInWeekGetter,
        TemporalPlainDateDaysInMonthGetter => TemporalPlainDateDaysInMonthGetter,
        TemporalPlainDateDaysInYearGetter => TemporalPlainDateDaysInYearGetter,
        TemporalPlainDateMonthsInYearGetter => TemporalPlainDateMonthsInYearGetter,
        TemporalPlainDateInLeapYearGetter => TemporalPlainDateInLeapYearGetter,
    }
}

/// PlainDate: string and conversion methods.
native_family! {
    pub(crate) PlainDateConversionNative {
        TemporalPlainDateToString => TemporalPlainDateToString,
        TemporalPlainDateToJSON => TemporalPlainDateToJSON,
        TemporalPlainDateToLocaleString => TemporalPlainDateToLocaleString,
        TemporalPlainDateToPlainDateTime => TemporalPlainDateToPlainDateTime,
        TemporalPlainDateToPlainMonthDay => TemporalPlainDateToPlainMonthDay,
        TemporalPlainDateToPlainYearMonth => TemporalPlainDateToPlainYearMonth,
        TemporalPlainDateToZonedDateTime => TemporalPlainDateToZonedDateTime,
        TemporalPlainDateEquals => TemporalPlainDateEquals,
        TemporalPlainDateWith => TemporalPlainDateWith,
    }
}

/// PlainDate: calendar, arithmetic and difference methods.
native_family! {
    pub(crate) PlainDateMoreNative {
        TemporalPlainDateWithCalendar => TemporalPlainDateWithCalendar,
        TemporalPlainDateValueOf => TemporalPlainDateValueOf,
        TemporalPlainDateAdd => TemporalPlainDateAdd,
        TemporalPlainDateSubtract => TemporalPlainDateSubtract,
        TemporalPlainDateUntil => TemporalPlainDateUntil,
        TemporalPlainDateSince => TemporalPlainDateSince,
    }
}

/// PlainDateTime: the constructor, statics and the main methods.
native_family! {
    pub(crate) PlainDateTimeNative {
        TemporalPlainDateTime => TemporalPlainDateTime,
        TemporalPlainDateTimeFrom => TemporalPlainDateTimeFrom,
        TemporalPlainDateTimeCompare => TemporalPlainDateTimeCompare,
        TemporalPlainDateTimeAdd => TemporalPlainDateTimeAdd,
        TemporalPlainDateTimeSubtract => TemporalPlainDateTimeSubtract,
        TemporalPlainDateTimeRound => TemporalPlainDateTimeRound,
        TemporalPlainDateTimeUntil => TemporalPlainDateTimeUntil,
        TemporalPlainDateTimeSince => TemporalPlainDateTimeSince,
        TemporalPlainDateTimeToString => TemporalPlainDateTimeToString,
        TemporalPlainDateTimeToJSON => TemporalPlainDateTimeToJSON,
        TemporalPlainDateTimeToPlainDate => TemporalPlainDateTimeToPlainDate,
        TemporalPlainDateTimeToPlainTime => TemporalPlainDateTimeToPlainTime,
        TemporalPlainDateTimeValueOf => TemporalPlainDateTimeValueOf,
        TemporalPlainDateTimeToZonedDateTime => TemporalPlainDateTimeToZonedDateTime,
        TemporalPlainDateTimeWith => TemporalPlainDateTimeWith,
        TemporalPlainDateTimeWithCalendar => TemporalPlainDateTimeWithCalendar,
        TemporalPlainDateTimeWithPlainTime => TemporalPlainDateTimeWithPlainTime,
    }
}

/// PlainDateTime: the calendar field getters.
native_family! {
    pub(crate) PlainDateTimeFieldNative {
        TemporalPlainDateTimeCalendarIdGetter => TemporalPlainDateTimeCalendarIdGetter,
        TemporalPlainDateTimeYearGetter => TemporalPlainDateTimeYearGetter,
        TemporalPlainDateTimeMonthGetter => TemporalPlainDateTimeMonthGetter,
        TemporalPlainDateTimeMonthCodeGetter => TemporalPlainDateTimeMonthCodeGetter,
        TemporalPlainDateTimeDayGetter => TemporalPlainDateTimeDayGetter,
        TemporalPlainDateTimeEraGetter => TemporalPlainDateTimeEraGetter,
        TemporalPlainDateTimeEraYearGetter => TemporalPlainDateTimeEraYearGetter,
        TemporalPlainDateTimeDayOfWeekGetter => TemporalPlainDateTimeDayOfWeekGetter,
        TemporalPlainDateTimeDayOfYearGetter => TemporalPlainDateTimeDayOfYearGetter,
        TemporalPlainDateTimeWeekOfYearGetter => TemporalPlainDateTimeWeekOfYearGetter,
        TemporalPlainDateTimeYearOfWeekGetter => TemporalPlainDateTimeYearOfWeekGetter,
    }
}

/// PlainDateTime: the time field getters and equality.
native_family! {
    pub(crate) PlainDateTimeMoreNative {
        TemporalPlainDateTimeDaysInWeekGetter => TemporalPlainDateTimeDaysInWeekGetter,
        TemporalPlainDateTimeDaysInMonthGetter => TemporalPlainDateTimeDaysInMonthGetter,
        TemporalPlainDateTimeDaysInYearGetter => TemporalPlainDateTimeDaysInYearGetter,
        TemporalPlainDateTimeMonthsInYearGetter => TemporalPlainDateTimeMonthsInYearGetter,
        TemporalPlainDateTimeInLeapYearGetter => TemporalPlainDateTimeInLeapYearGetter,
        TemporalPlainDateTimeHourGetter => TemporalPlainDateTimeHourGetter,
        TemporalPlainDateTimeMinuteGetter => TemporalPlainDateTimeMinuteGetter,
        TemporalPlainDateTimeSecondGetter => TemporalPlainDateTimeSecondGetter,
        TemporalPlainDateTimeMillisecondGetter => TemporalPlainDateTimeMillisecondGetter,
        TemporalPlainDateTimeMicrosecondGetter => TemporalPlainDateTimeMicrosecondGetter,
        TemporalPlainDateTimeNanosecondGetter => TemporalPlainDateTimeNanosecondGetter,
        TemporalPlainDateTimeEquals => TemporalPlainDateTimeEquals,
    }
}

/// PlainTime: the constructor, statics and methods.
native_family! {
    pub(crate) PlainTimeNative {
        TemporalPlainTime => TemporalPlainTime,
        TemporalPlainTimeFrom => TemporalPlainTimeFrom,
        TemporalPlainTimeCompare => TemporalPlainTimeCompare,
        TemporalPlainTimeAdd => TemporalPlainTimeAdd,
        TemporalPlainTimeSubtract => TemporalPlainTimeSubtract,
        TemporalPlainTimeEquals => TemporalPlainTimeEquals,
        TemporalPlainTimeHourGetter => TemporalPlainTimeHourGetter,
        TemporalPlainTimeMinuteGetter => TemporalPlainTimeMinuteGetter,
        TemporalPlainTimeSecondGetter => TemporalPlainTimeSecondGetter,
        TemporalPlainTimeMillisecondGetter => TemporalPlainTimeMillisecondGetter,
        TemporalPlainTimeMicrosecondGetter => TemporalPlainTimeMicrosecondGetter,
        TemporalPlainTimeNanosecondGetter => TemporalPlainTimeNanosecondGetter,
        TemporalPlainTimeValueOf => TemporalPlainTimeValueOf,
        TemporalPlainTimeRound => TemporalPlainTimeRound,
        TemporalPlainTimeUntil => TemporalPlainTimeUntil,
        TemporalPlainTimeSince => TemporalPlainTimeSince,
        TemporalPlainTimeToString => TemporalPlainTimeToString,
        TemporalPlainTimeToJSON => TemporalPlainTimeToJSON,
        TemporalPlainTimeWith => TemporalPlainTimeWith,
    }
}

/// PlainMonthDay and PlainYearMonth: the statics, getters and equality.
native_family! {
    pub(crate) CalendarProjectionNative {
        TemporalPlainMonthDay => TemporalPlainMonthDay,
        TemporalPlainMonthDayFrom => TemporalPlainMonthDayFrom,
        TemporalPlainMonthDayCompare => TemporalPlainMonthDayCompare,
        TemporalPlainMonthDayCalendarIdGetter => TemporalPlainMonthDayCalendarIdGetter,
        TemporalPlainMonthDayDayGetter => TemporalPlainMonthDayDayGetter,
        TemporalPlainMonthDayMonthCodeGetter => TemporalPlainMonthDayMonthCodeGetter,
        TemporalPlainMonthDayEquals => TemporalPlainMonthDayEquals,
        TemporalPlainMonthDayToPlainDate => TemporalPlainMonthDayToPlainDate,
        TemporalPlainMonthDayWith => TemporalPlainMonthDayWith,
        TemporalPlainMonthDayValueOf => TemporalPlainMonthDayValueOf,
        TemporalPlainYearMonth => TemporalPlainYearMonth,
        TemporalPlainYearMonthFrom => TemporalPlainYearMonthFrom,
        TemporalPlainYearMonthCompare => TemporalPlainYearMonthCompare,
        TemporalPlainYearMonthCalendarIdGetter => TemporalPlainYearMonthCalendarIdGetter,
        TemporalPlainYearMonthYearGetter => TemporalPlainYearMonthYearGetter,
        TemporalPlainYearMonthMonthGetter => TemporalPlainYearMonthMonthGetter,
        TemporalPlainYearMonthMonthCodeGetter => TemporalPlainYearMonthMonthCodeGetter,
        TemporalPlainYearMonthEraGetter => TemporalPlainYearMonthEraGetter,
        TemporalPlainYearMonthEraYearGetter => TemporalPlainYearMonthEraYearGetter,
        TemporalPlainYearMonthReferenceISODayGetter => TemporalPlainYearMonthReferenceISODayGetter,
        TemporalPlainYearMonthDaysInMonthGetter => TemporalPlainYearMonthDaysInMonthGetter,
        TemporalPlainYearMonthDaysInYearGetter => TemporalPlainYearMonthDaysInYearGetter,
        TemporalPlainYearMonthMonthsInYearGetter => TemporalPlainYearMonthMonthsInYearGetter,
        TemporalPlainYearMonthInLeapYearGetter => TemporalPlainYearMonthInLeapYearGetter,
        TemporalPlainYearMonthEquals => TemporalPlainYearMonthEquals,
    }
}

/// PlainYearMonth: arithmetic and difference.
native_family! {
    pub(crate) CalendarProjectionArithmeticNative {
        TemporalPlainYearMonthAdd => TemporalPlainYearMonthAdd,
        TemporalPlainYearMonthSubtract => TemporalPlainYearMonthSubtract,
        TemporalPlainYearMonthUntil => TemporalPlainYearMonthUntil,
    }
}

/// PlainYearMonth: the remaining methods.
native_family! {
    pub(crate) CalendarProjectionMoreNative {
        TemporalPlainYearMonthSince => TemporalPlainYearMonthSince,
        TemporalPlainYearMonthWith => TemporalPlainYearMonthWith,
        TemporalPlainYearMonthValueOf => TemporalPlainYearMonthValueOf,
        TemporalPlainYearMonthToPlainDate => TemporalPlainYearMonthToPlainDate,
    }
}

/// ZonedDateTime: the constructor, statics and the main methods.
native_family! {
    pub(crate) ZonedDateTimeNative {
        TemporalZonedDateTime => TemporalZonedDateTime,
        TemporalZonedDateTimeFrom => TemporalZonedDateTimeFrom,
        TemporalZonedDateTimeCompare => TemporalZonedDateTimeCompare,
        TemporalZonedDateTimeEquals => TemporalZonedDateTimeEquals,
        TemporalZonedDateTimeWith => TemporalZonedDateTimeWith,
        TemporalZonedDateTimeWithTimeZone => TemporalZonedDateTimeWithTimeZone,
        TemporalZonedDateTimeWithCalendar => TemporalZonedDateTimeWithCalendar,
        TemporalZonedDateTimeWithPlainTime => TemporalZonedDateTimeWithPlainTime,
        TemporalZonedDateTimeToInstant => TemporalZonedDateTimeToInstant,
        TemporalZonedDateTimeToPlainDate => TemporalZonedDateTimeToPlainDate,
        TemporalZonedDateTimeToPlainDateTime => TemporalZonedDateTimeToPlainDateTime,
        TemporalZonedDateTimeToPlainTime => TemporalZonedDateTimeToPlainTime,
        TemporalZonedDateTimeValueOf => TemporalZonedDateTimeValueOf,
        TemporalZonedDateTimeAdd => TemporalZonedDateTimeAdd,
        TemporalZonedDateTimeSubtract => TemporalZonedDateTimeSubtract,
        TemporalZonedDateTimeGetTimeZoneTransition => TemporalZonedDateTimeGetTimeZoneTransition,
        TemporalZonedDateTimeStartOfDay => TemporalZonedDateTimeStartOfDay,
        TemporalZonedDateTimeRound => TemporalZonedDateTimeRound,
        TemporalZonedDateTimeUntil => TemporalZonedDateTimeUntil,
        TemporalZonedDateTimeSince => TemporalZonedDateTimeSince,
        TemporalZonedDateTimeToString => TemporalZonedDateTimeToString,
        TemporalZonedDateTimeToJSON => TemporalZonedDateTimeToJSON,
        TemporalZonedDateTimeToLocaleString => TemporalZonedDateTimeToLocaleString,
    }
}

/// ZonedDateTime: the first field getters.
native_family! {
    pub(crate) ZonedDateTimeFieldNative {
        TemporalZonedDateTimeEpochNanosecondsGetter => TemporalZonedDateTimeEpochNanosecondsGetter,
        TemporalZonedDateTimeTimeZoneIdGetter => TemporalZonedDateTimeTimeZoneIdGetter,
        TemporalZonedDateTimeCalendarIdGetter => TemporalZonedDateTimeCalendarIdGetter,
        TemporalZonedDateTimeYearGetter => TemporalZonedDateTimeYearGetter,
        TemporalZonedDateTimeMonthGetter => TemporalZonedDateTimeMonthGetter,
    }
}

/// ZonedDateTime: the remaining field and offset getters.
native_family! {
    pub(crate) ZonedDateTimeMoreNative {
        TemporalZonedDateTimeMonthCodeGetter => TemporalZonedDateTimeMonthCodeGetter,
        TemporalZonedDateTimeDayGetter => TemporalZonedDateTimeDayGetter,
        TemporalZonedDateTimeHourGetter => TemporalZonedDateTimeHourGetter,
        TemporalZonedDateTimeMinuteGetter => TemporalZonedDateTimeMinuteGetter,
        TemporalZonedDateTimeSecondGetter => TemporalZonedDateTimeSecondGetter,
        TemporalZonedDateTimeMillisecondGetter => TemporalZonedDateTimeMillisecondGetter,
        TemporalZonedDateTimeMicrosecondGetter => TemporalZonedDateTimeMicrosecondGetter,
        TemporalZonedDateTimeNanosecondGetter => TemporalZonedDateTimeNanosecondGetter,
        TemporalZonedDateTimeEraGetter => TemporalZonedDateTimeEraGetter,
        TemporalZonedDateTimeEraYearGetter => TemporalZonedDateTimeEraYearGetter,
        TemporalZonedDateTimeDayOfWeekGetter => TemporalZonedDateTimeDayOfWeekGetter,
        TemporalZonedDateTimeDayOfYearGetter => TemporalZonedDateTimeDayOfYearGetter,
        TemporalZonedDateTimeWeekOfYearGetter => TemporalZonedDateTimeWeekOfYearGetter,
        TemporalZonedDateTimeYearOfWeekGetter => TemporalZonedDateTimeYearOfWeekGetter,
        TemporalZonedDateTimeDaysInWeekGetter => TemporalZonedDateTimeDaysInWeekGetter,
        TemporalZonedDateTimeDaysInMonthGetter => TemporalZonedDateTimeDaysInMonthGetter,
        TemporalZonedDateTimeDaysInYearGetter => TemporalZonedDateTimeDaysInYearGetter,
        TemporalZonedDateTimeMonthsInYearGetter => TemporalZonedDateTimeMonthsInYearGetter,
        TemporalZonedDateTimeInLeapYearGetter => TemporalZonedDateTimeInLeapYearGetter,
        TemporalZonedDateTimeEpochMillisecondsGetter => TemporalZonedDateTimeEpochMillisecondsGetter,
        TemporalZonedDateTimeHoursInDayGetter => TemporalZonedDateTimeHoursInDayGetter,
        TemporalZonedDateTimeOffsetGetter => TemporalZonedDateTimeOffsetGetter,
        TemporalZonedDateTimeOffsetNanosecondsGetter => TemporalZonedDateTimeOffsetNanosecondsGetter,
    }
}

/// Instant: the constructor, statics and methods.
native_family! {
    pub(crate) InstantNative {
        TemporalInstant => TemporalInstant,
        TemporalInstantFrom => TemporalInstantFrom,
        TemporalInstantCompare => TemporalInstantCompare,
        TemporalInstantFromEpochMilliseconds => TemporalInstantFromEpochMilliseconds,
        TemporalInstantFromEpochNanoseconds => TemporalInstantFromEpochNanoseconds,
        TemporalInstantEpochNanosecondsGetter => TemporalInstantEpochNanosecondsGetter,
        TemporalInstantEpochMillisecondsGetter => TemporalInstantEpochMillisecondsGetter,
        TemporalInstantToString => TemporalInstantToString,
        TemporalInstantToJSON => TemporalInstantToJSON,
        TemporalInstantValueOf => TemporalInstantValueOf,
        TemporalInstantEquals => TemporalInstantEquals,
        TemporalInstantAdd => TemporalInstantAdd,
        TemporalInstantSubtract => TemporalInstantSubtract,
        TemporalInstantRound => TemporalInstantRound,
        TemporalInstantSince => TemporalInstantSince,
        TemporalInstantUntil => TemporalInstantUntil,
        TemporalInstantToZonedDateTimeISO => TemporalInstantToZonedDateTimeISO,
    }
}

/// Temporal.Now: the clock reads.
native_family! {
    pub(crate) NowNative {
        TemporalNowInstant => TemporalNowInstant,
        TemporalNowPlainDateISO => TemporalNowPlainDateISO,
        TemporalNowPlainDateTimeISO => TemporalNowPlainDateTimeISO,
        TemporalNowPlainTimeISO => TemporalNowPlainTimeISO,
        TemporalNowTimeZoneId => TemporalNowTimeZoneId,
        TemporalNowZonedDateTimeISO => TemporalNowZonedDateTimeISO,
    }
}

/// PlainMonthDay and PlainYearMonth: the string conversions.
native_family! {
    pub(crate) ProjectionStringNative {
        TemporalPlainMonthDayToString => TemporalPlainMonthDayToString,
        TemporalPlainMonthDayToJSON => TemporalPlainMonthDayToJSON,
        TemporalPlainMonthDayToLocaleString => TemporalPlainMonthDayToLocaleString,
        TemporalPlainYearMonthToString => TemporalPlainYearMonthToString,
        TemporalPlainYearMonthToJSON => TemporalPlainYearMonthToJSON,
        TemporalPlainYearMonthToLocaleString => TemporalPlainYearMonthToLocaleString,
    }
}

#[quench_macros::ext(TemporalNativeVm)]
impl Vm {
    fn temporal_duration_route(
        &mut self,
        p: &ResidualProgram,
        call: DurationNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match call {
            DurationNative::TemporalDuration
            | DurationNative::TemporalDurationFrom
            | DurationNative::TemporalDurationCompare
            | DurationNative::TemporalDurationAdd
            | DurationNative::TemporalDurationSubtract
            | DurationNative::TemporalDurationWith
            | DurationNative::TemporalDurationAbs
            | DurationNative::TemporalDurationNegated
            | DurationNative::TemporalDurationTotal
            | DurationNative::TemporalDurationRound
            | DurationNative::TemporalDurationToString
            | DurationNative::TemporalDurationToJSON
            | DurationNative::TemporalDurationValueOf
            | DurationNative::TemporalDurationYearsGetter
            | DurationNative::TemporalDurationMonthsGetter
            | DurationNative::TemporalDurationWeeksGetter
            | DurationNative::TemporalDurationDaysGetter
            | DurationNative::TemporalDurationHoursGetter
            | DurationNative::TemporalDurationMinutesGetter
            | DurationNative::TemporalDurationSecondsGetter
            | DurationNative::TemporalDurationMillisecondsGetter
            | DurationNative::TemporalDurationMicrosecondsGetter
            | DurationNative::TemporalDurationNanosecondsGetter
            | DurationNative::TemporalDurationSignGetter
            | DurationNative::TemporalDurationBlankGetter => {
                self.temporal_duration_native(p, call.native(), this, args)
            }
        }
    }

    fn temporal_plain_date_route(
        &mut self,
        p: &ResidualProgram,
        call: PlainDateNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match call {
            PlainDateNative::TemporalPlainDate
            | PlainDateNative::TemporalPlainDateFrom
            | PlainDateNative::TemporalPlainDateCompare
            | PlainDateNative::TemporalPlainDateCalendarIdGetter
            | PlainDateNative::TemporalPlainDateYearGetter
            | PlainDateNative::TemporalPlainDateMonthGetter
            | PlainDateNative::TemporalPlainDateMonthCodeGetter
            | PlainDateNative::TemporalPlainDateDayGetter
            | PlainDateNative::TemporalPlainDateEraGetter
            | PlainDateNative::TemporalPlainDateEraYearGetter
            | PlainDateNative::TemporalPlainDateDayOfWeekGetter
            | PlainDateNative::TemporalPlainDateDayOfYearGetter
            | PlainDateNative::TemporalPlainDateWeekOfYearGetter
            | PlainDateNative::TemporalPlainDateYearOfWeekGetter
            | PlainDateNative::TemporalPlainDateDaysInWeekGetter
            | PlainDateNative::TemporalPlainDateDaysInMonthGetter
            | PlainDateNative::TemporalPlainDateDaysInYearGetter
            | PlainDateNative::TemporalPlainDateMonthsInYearGetter
            | PlainDateNative::TemporalPlainDateInLeapYearGetter => {
                self.temporal_plain_date_native(p, call.native(), this, args)
            }
        }
    }

    fn temporal_plain_date_conversion_route(
        &mut self,
        p: &ResidualProgram,
        call: PlainDateConversionNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match call {
            PlainDateConversionNative::TemporalPlainDateToString
            | PlainDateConversionNative::TemporalPlainDateToJSON
            | PlainDateConversionNative::TemporalPlainDateToLocaleString
            | PlainDateConversionNative::TemporalPlainDateToPlainDateTime
            | PlainDateConversionNative::TemporalPlainDateToPlainMonthDay
            | PlainDateConversionNative::TemporalPlainDateToPlainYearMonth
            | PlainDateConversionNative::TemporalPlainDateToZonedDateTime
            | PlainDateConversionNative::TemporalPlainDateEquals
            | PlainDateConversionNative::TemporalPlainDateWith => {
                self.temporal_plain_date_native(p, call.native(), this, args)
            }
        }
    }

    fn temporal_plain_date_more_route(
        &mut self,
        p: &ResidualProgram,
        call: PlainDateMoreNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match call {
            PlainDateMoreNative::TemporalPlainDateWithCalendar
            | PlainDateMoreNative::TemporalPlainDateValueOf => {
                self.temporal_plain_date_native(p, call.native(), this, args)
            }
            PlainDateMoreNative::TemporalPlainDateAdd
            | PlainDateMoreNative::TemporalPlainDateSubtract => {
                self.temporal_plain_date_arithmetic(p, call.native(), this, args)
            }
            PlainDateMoreNative::TemporalPlainDateUntil
            | PlainDateMoreNative::TemporalPlainDateSince => {
                self.temporal_plain_date_difference(p, call.native(), this, args)
            }
        }
    }

    fn temporal_plain_date_time_route(
        &mut self,
        p: &ResidualProgram,
        call: PlainDateTimeNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match call {
            PlainDateTimeNative::TemporalPlainDateTime
            | PlainDateTimeNative::TemporalPlainDateTimeFrom
            | PlainDateTimeNative::TemporalPlainDateTimeCompare
            | PlainDateTimeNative::TemporalPlainDateTimeAdd
            | PlainDateTimeNative::TemporalPlainDateTimeSubtract
            | PlainDateTimeNative::TemporalPlainDateTimeRound
            | PlainDateTimeNative::TemporalPlainDateTimeUntil
            | PlainDateTimeNative::TemporalPlainDateTimeSince
            | PlainDateTimeNative::TemporalPlainDateTimeToString
            | PlainDateTimeNative::TemporalPlainDateTimeToJSON
            | PlainDateTimeNative::TemporalPlainDateTimeToPlainDate
            | PlainDateTimeNative::TemporalPlainDateTimeToPlainTime
            | PlainDateTimeNative::TemporalPlainDateTimeValueOf
            | PlainDateTimeNative::TemporalPlainDateTimeToZonedDateTime
            | PlainDateTimeNative::TemporalPlainDateTimeWith
            | PlainDateTimeNative::TemporalPlainDateTimeWithCalendar
            | PlainDateTimeNative::TemporalPlainDateTimeWithPlainTime => {
                self.temporal_plain_date_time_native(p, call.native(), this, args)
            }
        }
    }

    fn temporal_plain_date_time_field_route(
        &mut self,
        p: &ResidualProgram,
        call: PlainDateTimeFieldNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match call {
            PlainDateTimeFieldNative::TemporalPlainDateTimeCalendarIdGetter
            | PlainDateTimeFieldNative::TemporalPlainDateTimeYearGetter
            | PlainDateTimeFieldNative::TemporalPlainDateTimeMonthGetter
            | PlainDateTimeFieldNative::TemporalPlainDateTimeMonthCodeGetter
            | PlainDateTimeFieldNative::TemporalPlainDateTimeDayGetter
            | PlainDateTimeFieldNative::TemporalPlainDateTimeEraGetter
            | PlainDateTimeFieldNative::TemporalPlainDateTimeEraYearGetter
            | PlainDateTimeFieldNative::TemporalPlainDateTimeDayOfWeekGetter
            | PlainDateTimeFieldNative::TemporalPlainDateTimeDayOfYearGetter
            | PlainDateTimeFieldNative::TemporalPlainDateTimeWeekOfYearGetter
            | PlainDateTimeFieldNative::TemporalPlainDateTimeYearOfWeekGetter => {
                self.temporal_plain_date_time_native(p, call.native(), this, args)
            }
        }
    }

    fn temporal_plain_date_time_more_route(
        &mut self,
        p: &ResidualProgram,
        call: PlainDateTimeMoreNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match call {
            PlainDateTimeMoreNative::TemporalPlainDateTimeDaysInWeekGetter
            | PlainDateTimeMoreNative::TemporalPlainDateTimeDaysInMonthGetter
            | PlainDateTimeMoreNative::TemporalPlainDateTimeDaysInYearGetter
            | PlainDateTimeMoreNative::TemporalPlainDateTimeMonthsInYearGetter
            | PlainDateTimeMoreNative::TemporalPlainDateTimeInLeapYearGetter
            | PlainDateTimeMoreNative::TemporalPlainDateTimeHourGetter
            | PlainDateTimeMoreNative::TemporalPlainDateTimeMinuteGetter
            | PlainDateTimeMoreNative::TemporalPlainDateTimeSecondGetter
            | PlainDateTimeMoreNative::TemporalPlainDateTimeMillisecondGetter
            | PlainDateTimeMoreNative::TemporalPlainDateTimeMicrosecondGetter
            | PlainDateTimeMoreNative::TemporalPlainDateTimeNanosecondGetter
            | PlainDateTimeMoreNative::TemporalPlainDateTimeEquals => {
                self.temporal_plain_date_time_native(p, call.native(), this, args)
            }
        }
    }

    fn temporal_plain_time_route(
        &mut self,
        p: &ResidualProgram,
        call: PlainTimeNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match call {
            PlainTimeNative::TemporalPlainTime
            | PlainTimeNative::TemporalPlainTimeFrom
            | PlainTimeNative::TemporalPlainTimeCompare
            | PlainTimeNative::TemporalPlainTimeAdd
            | PlainTimeNative::TemporalPlainTimeSubtract
            | PlainTimeNative::TemporalPlainTimeEquals
            | PlainTimeNative::TemporalPlainTimeHourGetter
            | PlainTimeNative::TemporalPlainTimeMinuteGetter
            | PlainTimeNative::TemporalPlainTimeSecondGetter
            | PlainTimeNative::TemporalPlainTimeMillisecondGetter
            | PlainTimeNative::TemporalPlainTimeMicrosecondGetter
            | PlainTimeNative::TemporalPlainTimeNanosecondGetter
            | PlainTimeNative::TemporalPlainTimeValueOf
            | PlainTimeNative::TemporalPlainTimeRound
            | PlainTimeNative::TemporalPlainTimeUntil
            | PlainTimeNative::TemporalPlainTimeSince
            | PlainTimeNative::TemporalPlainTimeToString
            | PlainTimeNative::TemporalPlainTimeToJSON
            | PlainTimeNative::TemporalPlainTimeWith => {
                self.temporal_plain_time_native(p, call.native(), this, args)
            }
        }
    }

    fn temporal_calendar_projection_route(
        &mut self,
        p: &ResidualProgram,
        call: CalendarProjectionNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match call {
            CalendarProjectionNative::TemporalPlainMonthDay
            | CalendarProjectionNative::TemporalPlainMonthDayFrom
            | CalendarProjectionNative::TemporalPlainMonthDayCompare
            | CalendarProjectionNative::TemporalPlainMonthDayCalendarIdGetter
            | CalendarProjectionNative::TemporalPlainMonthDayDayGetter
            | CalendarProjectionNative::TemporalPlainMonthDayMonthCodeGetter
            | CalendarProjectionNative::TemporalPlainMonthDayEquals
            | CalendarProjectionNative::TemporalPlainMonthDayToPlainDate
            | CalendarProjectionNative::TemporalPlainMonthDayWith
            | CalendarProjectionNative::TemporalPlainMonthDayValueOf
            | CalendarProjectionNative::TemporalPlainYearMonth
            | CalendarProjectionNative::TemporalPlainYearMonthFrom
            | CalendarProjectionNative::TemporalPlainYearMonthCompare
            | CalendarProjectionNative::TemporalPlainYearMonthCalendarIdGetter
            | CalendarProjectionNative::TemporalPlainYearMonthYearGetter
            | CalendarProjectionNative::TemporalPlainYearMonthMonthGetter
            | CalendarProjectionNative::TemporalPlainYearMonthMonthCodeGetter
            | CalendarProjectionNative::TemporalPlainYearMonthEraGetter
            | CalendarProjectionNative::TemporalPlainYearMonthEraYearGetter
            | CalendarProjectionNative::TemporalPlainYearMonthReferenceISODayGetter
            | CalendarProjectionNative::TemporalPlainYearMonthDaysInMonthGetter
            | CalendarProjectionNative::TemporalPlainYearMonthDaysInYearGetter
            | CalendarProjectionNative::TemporalPlainYearMonthMonthsInYearGetter
            | CalendarProjectionNative::TemporalPlainYearMonthInLeapYearGetter
            | CalendarProjectionNative::TemporalPlainYearMonthEquals => {
                self.temporal_calendar_projection_native(p, call.native(), this, args)
            }
        }
    }

    fn temporal_calendar_projection_arithmetic_route(
        &mut self,
        p: &ResidualProgram,
        call: CalendarProjectionArithmeticNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match call {
            CalendarProjectionArithmeticNative::TemporalPlainYearMonthAdd
            | CalendarProjectionArithmeticNative::TemporalPlainYearMonthSubtract
            | CalendarProjectionArithmeticNative::TemporalPlainYearMonthUntil => {
                self.temporal_calendar_projection_native(p, call.native(), this, args)
            }
        }
    }

    fn temporal_calendar_projection_more_route(
        &mut self,
        p: &ResidualProgram,
        call: CalendarProjectionMoreNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match call {
            CalendarProjectionMoreNative::TemporalPlainYearMonthSince
            | CalendarProjectionMoreNative::TemporalPlainYearMonthWith
            | CalendarProjectionMoreNative::TemporalPlainYearMonthValueOf
            | CalendarProjectionMoreNative::TemporalPlainYearMonthToPlainDate => {
                self.temporal_calendar_projection_native(p, call.native(), this, args)
            }
        }
    }

    fn temporal_zoned_date_time_route(
        &mut self,
        p: &ResidualProgram,
        call: ZonedDateTimeNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match call {
            ZonedDateTimeNative::TemporalZonedDateTime
            | ZonedDateTimeNative::TemporalZonedDateTimeFrom
            | ZonedDateTimeNative::TemporalZonedDateTimeCompare
            | ZonedDateTimeNative::TemporalZonedDateTimeEquals
            | ZonedDateTimeNative::TemporalZonedDateTimeWith
            | ZonedDateTimeNative::TemporalZonedDateTimeWithTimeZone
            | ZonedDateTimeNative::TemporalZonedDateTimeWithCalendar
            | ZonedDateTimeNative::TemporalZonedDateTimeWithPlainTime
            | ZonedDateTimeNative::TemporalZonedDateTimeToInstant
            | ZonedDateTimeNative::TemporalZonedDateTimeToPlainDate
            | ZonedDateTimeNative::TemporalZonedDateTimeToPlainDateTime
            | ZonedDateTimeNative::TemporalZonedDateTimeToPlainTime
            | ZonedDateTimeNative::TemporalZonedDateTimeValueOf
            | ZonedDateTimeNative::TemporalZonedDateTimeAdd
            | ZonedDateTimeNative::TemporalZonedDateTimeSubtract
            | ZonedDateTimeNative::TemporalZonedDateTimeGetTimeZoneTransition
            | ZonedDateTimeNative::TemporalZonedDateTimeStartOfDay
            | ZonedDateTimeNative::TemporalZonedDateTimeRound
            | ZonedDateTimeNative::TemporalZonedDateTimeUntil
            | ZonedDateTimeNative::TemporalZonedDateTimeSince
            | ZonedDateTimeNative::TemporalZonedDateTimeToString
            | ZonedDateTimeNative::TemporalZonedDateTimeToJSON
            | ZonedDateTimeNative::TemporalZonedDateTimeToLocaleString => {
                self.temporal_zoned_date_time_native(p, call.native(), this, args)
            }
        }
    }

    fn temporal_zoned_date_time_field_route(
        &mut self,
        p: &ResidualProgram,
        call: ZonedDateTimeFieldNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match call {
            ZonedDateTimeFieldNative::TemporalZonedDateTimeEpochNanosecondsGetter
            | ZonedDateTimeFieldNative::TemporalZonedDateTimeTimeZoneIdGetter
            | ZonedDateTimeFieldNative::TemporalZonedDateTimeCalendarIdGetter
            | ZonedDateTimeFieldNative::TemporalZonedDateTimeYearGetter
            | ZonedDateTimeFieldNative::TemporalZonedDateTimeMonthGetter => {
                self.temporal_zoned_date_time_native(p, call.native(), this, args)
            }
        }
    }

    fn temporal_zoned_date_time_more_route(
        &mut self,
        p: &ResidualProgram,
        call: ZonedDateTimeMoreNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match call {
            ZonedDateTimeMoreNative::TemporalZonedDateTimeMonthCodeGetter
            | ZonedDateTimeMoreNative::TemporalZonedDateTimeDayGetter
            | ZonedDateTimeMoreNative::TemporalZonedDateTimeHourGetter
            | ZonedDateTimeMoreNative::TemporalZonedDateTimeMinuteGetter
            | ZonedDateTimeMoreNative::TemporalZonedDateTimeSecondGetter
            | ZonedDateTimeMoreNative::TemporalZonedDateTimeMillisecondGetter
            | ZonedDateTimeMoreNative::TemporalZonedDateTimeMicrosecondGetter
            | ZonedDateTimeMoreNative::TemporalZonedDateTimeNanosecondGetter
            | ZonedDateTimeMoreNative::TemporalZonedDateTimeEraGetter
            | ZonedDateTimeMoreNative::TemporalZonedDateTimeEraYearGetter
            | ZonedDateTimeMoreNative::TemporalZonedDateTimeDayOfWeekGetter
            | ZonedDateTimeMoreNative::TemporalZonedDateTimeDayOfYearGetter
            | ZonedDateTimeMoreNative::TemporalZonedDateTimeWeekOfYearGetter
            | ZonedDateTimeMoreNative::TemporalZonedDateTimeYearOfWeekGetter
            | ZonedDateTimeMoreNative::TemporalZonedDateTimeDaysInWeekGetter
            | ZonedDateTimeMoreNative::TemporalZonedDateTimeDaysInMonthGetter
            | ZonedDateTimeMoreNative::TemporalZonedDateTimeDaysInYearGetter
            | ZonedDateTimeMoreNative::TemporalZonedDateTimeMonthsInYearGetter
            | ZonedDateTimeMoreNative::TemporalZonedDateTimeInLeapYearGetter
            | ZonedDateTimeMoreNative::TemporalZonedDateTimeEpochMillisecondsGetter
            | ZonedDateTimeMoreNative::TemporalZonedDateTimeHoursInDayGetter
            | ZonedDateTimeMoreNative::TemporalZonedDateTimeOffsetGetter
            | ZonedDateTimeMoreNative::TemporalZonedDateTimeOffsetNanosecondsGetter => {
                self.temporal_zoned_date_time_native(p, call.native(), this, args)
            }
        }
    }

    fn temporal_instant_route(
        &mut self,
        p: &ResidualProgram,
        call: InstantNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match call {
            InstantNative::TemporalInstant
            | InstantNative::TemporalInstantFrom
            | InstantNative::TemporalInstantCompare
            | InstantNative::TemporalInstantFromEpochMilliseconds
            | InstantNative::TemporalInstantFromEpochNanoseconds
            | InstantNative::TemporalInstantEpochNanosecondsGetter
            | InstantNative::TemporalInstantEpochMillisecondsGetter
            | InstantNative::TemporalInstantToString
            | InstantNative::TemporalInstantToJSON
            | InstantNative::TemporalInstantValueOf
            | InstantNative::TemporalInstantEquals
            | InstantNative::TemporalInstantAdd
            | InstantNative::TemporalInstantSubtract
            | InstantNative::TemporalInstantRound
            | InstantNative::TemporalInstantSince
            | InstantNative::TemporalInstantUntil
            | InstantNative::TemporalInstantToZonedDateTimeISO => {
                self.temporal_instant_native(p, call.native(), this, args)
            }
        }
    }

    fn temporal_now_route(
        &mut self,
        p: &ResidualProgram,
        call: NowNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match call {
            NowNative::TemporalNowInstant
            | NowNative::TemporalNowPlainDateISO
            | NowNative::TemporalNowPlainDateTimeISO
            | NowNative::TemporalNowPlainTimeISO
            | NowNative::TemporalNowTimeZoneId
            | NowNative::TemporalNowZonedDateTimeISO => {
                self.temporal_now_native(p, call.native(), args)
            }
        }
    }

    fn temporal_projection_route(
        &mut self,
        p: &ResidualProgram,
        call: ProjectionStringNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match call {
            ProjectionStringNative::TemporalPlainMonthDayToString
            | ProjectionStringNative::TemporalPlainMonthDayToJSON
            | ProjectionStringNative::TemporalPlainMonthDayToLocaleString
            | ProjectionStringNative::TemporalPlainYearMonthToString
            | ProjectionStringNative::TemporalPlainYearMonthToJSON
            | ProjectionStringNative::TemporalPlainYearMonthToLocaleString => {
                crate::temporal_date_projection::native(self, p, call.native(), this, args)
            }
        }
    }
}
