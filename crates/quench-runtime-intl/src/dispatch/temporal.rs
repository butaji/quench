//! The Temporal natives, grouped by the value family each one serves. Each family's handler matches
//! every member of its family.

use crate::intl_prelude::*;
use quench_runtime::native_family;
use quench_temporal::{Arithmetic, DifferenceDirection};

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
                self.temporal_duration_native(p, call, this, args)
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
            PlainDateNative::TemporalPlainDate => {
                Err(self.type_error(p, "Temporal.PlainDate requires new".into()))
            }
            PlainDateNative::TemporalPlainDateFrom => {
                let constructor = self.temporal_plain_date_constructor(p)?;
                self.temporal_plain_date_from(p, constructor, args)
            }
            PlainDateNative::TemporalPlainDateCompare => self.temporal_plain_date_compare(p, args),
            PlainDateNative::TemporalPlainDateCalendarIdGetter => {
                self.temporal_plain_date_calendar_id_getter(p, this)
            }
            PlainDateNative::TemporalPlainDateYearGetter => {
                self.temporal_plain_date_year_getter(p, this)
            }
            PlainDateNative::TemporalPlainDateMonthGetter => {
                self.temporal_plain_date_month_getter(p, this)
            }
            PlainDateNative::TemporalPlainDateMonthCodeGetter => {
                self.temporal_plain_date_month_code_getter(p, this)
            }
            PlainDateNative::TemporalPlainDateDayGetter => {
                self.temporal_plain_date_day_getter(p, this)
            }
            PlainDateNative::TemporalPlainDateEraGetter => {
                self.temporal_plain_date_era_getter(p, this)
            }
            PlainDateNative::TemporalPlainDateEraYearGetter => {
                self.temporal_plain_date_era_year_getter(p, this)
            }
            PlainDateNative::TemporalPlainDateDayOfWeekGetter => {
                self.temporal_plain_date_day_of_week_getter(p, this)
            }
            PlainDateNative::TemporalPlainDateDayOfYearGetter => {
                self.temporal_plain_date_day_of_year_getter(p, this)
            }
            PlainDateNative::TemporalPlainDateWeekOfYearGetter => {
                self.temporal_plain_date_week_of_year_getter(p, this)
            }
            PlainDateNative::TemporalPlainDateYearOfWeekGetter => {
                self.temporal_plain_date_year_of_week_getter(p, this)
            }
            PlainDateNative::TemporalPlainDateDaysInWeekGetter => {
                self.temporal_plain_date_days_in_week_getter(p, this)
            }
            PlainDateNative::TemporalPlainDateDaysInMonthGetter => {
                self.temporal_plain_date_days_in_month_getter(p, this)
            }
            PlainDateNative::TemporalPlainDateDaysInYearGetter => {
                self.temporal_plain_date_days_in_year_getter(p, this)
            }
            PlainDateNative::TemporalPlainDateMonthsInYearGetter => {
                self.temporal_plain_date_months_in_year_getter(p, this)
            }
            PlainDateNative::TemporalPlainDateInLeapYearGetter => {
                self.temporal_plain_date_in_leap_year_getter(p, this)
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
            PlainDateConversionNative::TemporalPlainDateToString => {
                self.temporal_plain_date_to_string_method(p, this, args)
            }
            PlainDateConversionNative::TemporalPlainDateToJSON => {
                self.temporal_plain_date_to_json(p, this)
            }
            PlainDateConversionNative::TemporalPlainDateToLocaleString => {
                self.temporal_to_locale_string(p, this, args)
            }
            PlainDateConversionNative::TemporalPlainDateToPlainDateTime => {
                crate::temporal_plain_date_time_conversion::convert(self, p, this, args)
            }
            PlainDateConversionNative::TemporalPlainDateToPlainMonthDay => {
                crate::temporal_date_projection::to_plain_month_day(self, p, this)
            }
            PlainDateConversionNative::TemporalPlainDateToPlainYearMonth => {
                crate::temporal_date_projection::to_plain_year_month(self, p, this)
            }
            PlainDateConversionNative::TemporalPlainDateToZonedDateTime => {
                crate::temporal_date_projection::to_zoned_date_time(self, p, this, args)
            }
            PlainDateConversionNative::TemporalPlainDateEquals => {
                self.temporal_plain_date_equals(p, this, args)
            }
            PlainDateConversionNative::TemporalPlainDateWith => {
                self.temporal_plain_date_with(p, this, args)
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
            PlainDateMoreNative::TemporalPlainDateWithCalendar => {
                self.temporal_plain_date_with_calendar(p, this, args)
            }
            PlainDateMoreNative::TemporalPlainDateValueOf => Err(self.type_error(
                p,
                "Temporal.PlainDate.prototype.valueOf is not allowed".into(),
            )),
            PlainDateMoreNative::TemporalPlainDateAdd => {
                self.temporal_plain_date_arithmetic(p, Arithmetic::Add, this, args)
            }
            PlainDateMoreNative::TemporalPlainDateSubtract => {
                self.temporal_plain_date_arithmetic(p, Arithmetic::Subtract, this, args)
            }
            PlainDateMoreNative::TemporalPlainDateUntil => {
                self.temporal_plain_date_difference(p, DifferenceDirection::Until, this, args)
            }
            PlainDateMoreNative::TemporalPlainDateSince => {
                self.temporal_plain_date_difference(p, DifferenceDirection::Since, this, args)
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
            PlainDateTimeNative::TemporalPlainDateTime => {
                Err(self.type_error(p, "Temporal.PlainDateTime requires new".into()))
            }
            PlainDateTimeNative::TemporalPlainDateTimeFrom => {
                let constructor = self.temporal_plain_date_time_constructor(p)?;
                self.temporal_plain_date_time_from(p, constructor, args)
            }
            PlainDateTimeNative::TemporalPlainDateTimeCompare => {
                self.temporal_plain_date_time_compare(p, args)
            }
            PlainDateTimeNative::TemporalPlainDateTimeAdd => {
                self.temporal_plain_date_time_arithmetic(p, Arithmetic::Add, this, args)
            }
            PlainDateTimeNative::TemporalPlainDateTimeSubtract => {
                self.temporal_plain_date_time_arithmetic(p, Arithmetic::Subtract, this, args)
            }
            PlainDateTimeNative::TemporalPlainDateTimeRound => {
                self.temporal_plain_date_time_round(p, this, args)
            }
            PlainDateTimeNative::TemporalPlainDateTimeUntil => {
                self.temporal_plain_date_time_difference(p, DifferenceDirection::Until, this, args)
            }
            PlainDateTimeNative::TemporalPlainDateTimeSince => {
                self.temporal_plain_date_time_difference(p, DifferenceDirection::Since, this, args)
            }
            PlainDateTimeNative::TemporalPlainDateTimeToString => {
                self.temporal_plain_date_time_to_text(p, this, args.first().copied().unwrap_or(Value::UNDEFINED))
            }
            PlainDateTimeNative::TemporalPlainDateTimeToJSON => {
                self.temporal_plain_date_time_to_text(p, this, Value::UNDEFINED)
            }
            PlainDateTimeNative::TemporalPlainDateTimeToPlainDate => {
                self.temporal_plain_date_time_to_plain_date(p, this)
            }
            PlainDateTimeNative::TemporalPlainDateTimeToPlainTime => {
                self.temporal_plain_date_time_to_plain_time(p, this)
            }
            PlainDateTimeNative::TemporalPlainDateTimeValueOf => {
                Err(self.type_error(p, "Cannot convert PlainDateTime to a number".into()))
            }
            PlainDateTimeNative::TemporalPlainDateTimeToZonedDateTime => {
                self.temporal_plain_date_time_to_zoned_date_time(p, this, args)
            }
            PlainDateTimeNative::TemporalPlainDateTimeWith => {
                self.temporal_plain_date_time_with(p, this, args)
            }
            PlainDateTimeNative::TemporalPlainDateTimeWithCalendar => {
                self.temporal_plain_date_time_with_calendar(p, this, args)
            }
            PlainDateTimeNative::TemporalPlainDateTimeWithPlainTime => {
                self.temporal_plain_date_time_with_plain_time(p, this, args)
            }
        }
    }

    fn temporal_plain_date_time_field_route(
        &mut self,
        p: &ResidualProgram,
        call: PlainDateTimeFieldNative,
        this: Value,
    ) -> Result<Value, JsError> {
        match call {
            PlainDateTimeFieldNative::TemporalPlainDateTimeCalendarIdGetter => {
                self.temporal_plain_date_time_calendar_id_getter(p, this)
            }
            PlainDateTimeFieldNative::TemporalPlainDateTimeYearGetter => {
                self.temporal_plain_date_time_year_getter(p, this)
            }
            PlainDateTimeFieldNative::TemporalPlainDateTimeMonthGetter => {
                self.temporal_plain_date_time_month_getter(p, this)
            }
            PlainDateTimeFieldNative::TemporalPlainDateTimeMonthCodeGetter => {
                self.temporal_plain_date_time_month_code_getter(p, this)
            }
            PlainDateTimeFieldNative::TemporalPlainDateTimeDayGetter => {
                self.temporal_plain_date_time_day_getter(p, this)
            }
            PlainDateTimeFieldNative::TemporalPlainDateTimeEraGetter => {
                self.temporal_plain_date_time_era_getter(p, this)
            }
            PlainDateTimeFieldNative::TemporalPlainDateTimeEraYearGetter => {
                self.temporal_plain_date_time_era_year_getter(p, this)
            }
            PlainDateTimeFieldNative::TemporalPlainDateTimeDayOfWeekGetter => {
                self.temporal_plain_date_time_day_of_week_getter(p, this)
            }
            PlainDateTimeFieldNative::TemporalPlainDateTimeDayOfYearGetter => {
                self.temporal_plain_date_time_day_of_year_getter(p, this)
            }
            PlainDateTimeFieldNative::TemporalPlainDateTimeWeekOfYearGetter => {
                self.temporal_plain_date_time_week_of_year_getter(p, this)
            }
            PlainDateTimeFieldNative::TemporalPlainDateTimeYearOfWeekGetter => {
                self.temporal_plain_date_time_year_of_week_getter(p, this)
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
            PlainDateTimeMoreNative::TemporalPlainDateTimeDaysInWeekGetter => {
                self.temporal_plain_date_time_days_in_week_getter(p, this)
            }
            PlainDateTimeMoreNative::TemporalPlainDateTimeDaysInMonthGetter => {
                self.temporal_plain_date_time_days_in_month_getter(p, this)
            }
            PlainDateTimeMoreNative::TemporalPlainDateTimeDaysInYearGetter => {
                self.temporal_plain_date_time_days_in_year_getter(p, this)
            }
            PlainDateTimeMoreNative::TemporalPlainDateTimeMonthsInYearGetter => {
                self.temporal_plain_date_time_months_in_year_getter(p, this)
            }
            PlainDateTimeMoreNative::TemporalPlainDateTimeInLeapYearGetter => {
                self.temporal_plain_date_time_in_leap_year_getter(p, this)
            }
            PlainDateTimeMoreNative::TemporalPlainDateTimeHourGetter => {
                self.temporal_plain_date_time_hour_getter(p, this)
            }
            PlainDateTimeMoreNative::TemporalPlainDateTimeMinuteGetter => {
                self.temporal_plain_date_time_minute_getter(p, this)
            }
            PlainDateTimeMoreNative::TemporalPlainDateTimeSecondGetter => {
                self.temporal_plain_date_time_second_getter(p, this)
            }
            PlainDateTimeMoreNative::TemporalPlainDateTimeMillisecondGetter => {
                self.temporal_plain_date_time_millisecond_getter(p, this)
            }
            PlainDateTimeMoreNative::TemporalPlainDateTimeMicrosecondGetter => {
                self.temporal_plain_date_time_microsecond_getter(p, this)
            }
            PlainDateTimeMoreNative::TemporalPlainDateTimeNanosecondGetter => {
                self.temporal_plain_date_time_nanosecond_getter(p, this)
            }
            PlainDateTimeMoreNative::TemporalPlainDateTimeEquals => {
                self.temporal_plain_date_time_equals(p, this, args)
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
        let argument = args.first().copied().unwrap_or(Value::UNDEFINED);
        match call {
            PlainTimeNative::TemporalPlainTime => {
                Err(self.type_error(p, "Temporal.PlainTime requires new".into()))
            }
            PlainTimeNative::TemporalPlainTimeFrom => self.temporal_plain_time_from(p, args),
            PlainTimeNative::TemporalPlainTimeCompare => self.temporal_plain_time_compare(p, args),
            PlainTimeNative::TemporalPlainTimeAdd => {
                self.temporal_plain_time_brand(p, this)?;
                self.temporal_plain_time_add(p, Arithmetic::Add, this, args)
            }
            PlainTimeNative::TemporalPlainTimeSubtract => {
                self.temporal_plain_time_brand(p, this)?;
                self.temporal_plain_time_add(p, Arithmetic::Subtract, this, args)
            }
            PlainTimeNative::TemporalPlainTimeEquals => {
                self.temporal_plain_time_brand(p, this)?;
                self.temporal_plain_time_equals(p, this, args)
            }
            // The fields in `PLAIN_TIME_FIELDS` order: hour, minute, second, millisecond,
            // microsecond, nanosecond.
            PlainTimeNative::TemporalPlainTimeHourGetter => {
                self.temporal_plain_time_getter(p, this, 0)
            }
            PlainTimeNative::TemporalPlainTimeMinuteGetter => {
                self.temporal_plain_time_getter(p, this, 1)
            }
            PlainTimeNative::TemporalPlainTimeSecondGetter => {
                self.temporal_plain_time_getter(p, this, 2)
            }
            PlainTimeNative::TemporalPlainTimeMillisecondGetter => {
                self.temporal_plain_time_getter(p, this, 3)
            }
            PlainTimeNative::TemporalPlainTimeMicrosecondGetter => {
                self.temporal_plain_time_getter(p, this, 4)
            }
            PlainTimeNative::TemporalPlainTimeNanosecondGetter => {
                self.temporal_plain_time_getter(p, this, 5)
            }
            PlainTimeNative::TemporalPlainTimeValueOf => {
                Err(self.type_error(p, "Cannot convert PlainTime to a number".into()))
            }
            PlainTimeNative::TemporalPlainTimeRound => {
                self.temporal_plain_time_brand(p, this)?;
                self.temporal_plain_time_round(p, this, args)
            }
            PlainTimeNative::TemporalPlainTimeUntil => {
                self.temporal_plain_time_brand(p, this)?;
                self.temporal_plain_time_difference(p, DifferenceDirection::Until, this, args)
            }
            PlainTimeNative::TemporalPlainTimeSince => {
                self.temporal_plain_time_brand(p, this)?;
                self.temporal_plain_time_difference(p, DifferenceDirection::Since, this, args)
            }
            PlainTimeNative::TemporalPlainTimeToString => {
                self.temporal_plain_time_brand(p, this)?;
                self.temporal_plain_time_to_string(p, this, argument)
            }
            PlainTimeNative::TemporalPlainTimeToJSON => {
                self.temporal_plain_time_brand(p, this)?;
                self.temporal_plain_time_to_string(p, this, Value::UNDEFINED)
            }
            PlainTimeNative::TemporalPlainTimeWith => {
                self.temporal_plain_time_brand(p, this)?;
                self.temporal_plain_time_with(p, this, args)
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
            | CalendarProjectionNative::TemporalPlainYearMonth => {
                Err(self.incompatible_calendar_receiver(p))
            }
            CalendarProjectionNative::TemporalPlainMonthDayFrom => {
                self.plain_month_day_from(p, args)
            }
            CalendarProjectionNative::TemporalPlainMonthDayCompare => {
                self.plain_month_day_compare(p, args)
            }
            CalendarProjectionNative::TemporalPlainMonthDayCalendarIdGetter => {
                self.plain_month_day_calendar_id(p, this)
            }
            CalendarProjectionNative::TemporalPlainMonthDayDayGetter => {
                self.plain_month_day_day(p, this)
            }
            CalendarProjectionNative::TemporalPlainMonthDayMonthCodeGetter => {
                self.plain_month_day_month_code(p, this)
            }
            CalendarProjectionNative::TemporalPlainMonthDayEquals => {
                self.plain_month_day_equals(p, this, args)
            }
            CalendarProjectionNative::TemporalPlainMonthDayToPlainDate => {
                self.plain_month_day_to_plain_date(p, this, args)
            }
            CalendarProjectionNative::TemporalPlainMonthDayWith => {
                self.plain_month_day_with(p, this, args)
            }
            CalendarProjectionNative::TemporalPlainMonthDayValueOf => {
                self.plain_month_day_value_of(p, this)
            }
            CalendarProjectionNative::TemporalPlainYearMonthFrom => {
                self.plain_year_month_from(p, args)
            }
            CalendarProjectionNative::TemporalPlainYearMonthCompare => {
                self.plain_year_month_compare(p, args)
            }
            CalendarProjectionNative::TemporalPlainYearMonthCalendarIdGetter => {
                self.plain_year_month_calendar_id(p, this)
            }
            CalendarProjectionNative::TemporalPlainYearMonthYearGetter => {
                self.plain_year_month_year(p, this)
            }
            CalendarProjectionNative::TemporalPlainYearMonthMonthGetter => {
                self.plain_year_month_month(p, this)
            }
            CalendarProjectionNative::TemporalPlainYearMonthMonthCodeGetter => {
                self.plain_year_month_month_code(p, this)
            }
            CalendarProjectionNative::TemporalPlainYearMonthEraGetter => {
                self.plain_year_month_era(p, this)
            }
            CalendarProjectionNative::TemporalPlainYearMonthEraYearGetter => {
                self.plain_year_month_era_year(p, this)
            }
            CalendarProjectionNative::TemporalPlainYearMonthReferenceISODayGetter => {
                self.plain_year_month_reference_iso_day(p, this)
            }
            CalendarProjectionNative::TemporalPlainYearMonthDaysInMonthGetter => {
                self.plain_year_month_days_in_month(p, this)
            }
            CalendarProjectionNative::TemporalPlainYearMonthDaysInYearGetter => {
                self.plain_year_month_days_in_year(p, this)
            }
            CalendarProjectionNative::TemporalPlainYearMonthMonthsInYearGetter => {
                self.plain_year_month_months_in_year(p, this)
            }
            CalendarProjectionNative::TemporalPlainYearMonthInLeapYearGetter => {
                self.plain_year_month_in_leap_year(p, this)
            }
            CalendarProjectionNative::TemporalPlainYearMonthEquals => {
                self.plain_year_month_equals(p, this, args)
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
            CalendarProjectionArithmeticNative::TemporalPlainYearMonthAdd => {
                self.plain_year_month_add(p, this, args, Arithmetic::Add)
            }
            CalendarProjectionArithmeticNative::TemporalPlainYearMonthSubtract => {
                self.plain_year_month_add(p, this, args, Arithmetic::Subtract)
            }
            CalendarProjectionArithmeticNative::TemporalPlainYearMonthUntil => {
                self.plain_year_month_difference(p, this, args, DifferenceDirection::Until)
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
            CalendarProjectionMoreNative::TemporalPlainYearMonthSince => {
                self.plain_year_month_difference(p, this, args, DifferenceDirection::Since)
            }
            CalendarProjectionMoreNative::TemporalPlainYearMonthWith => {
                self.plain_year_month_with(p, this, args)
            }
            CalendarProjectionMoreNative::TemporalPlainYearMonthValueOf => {
                self.plain_year_month_value_of(p, this)
            }
            CalendarProjectionMoreNative::TemporalPlainYearMonthToPlainDate => {
                self.plain_year_month_to_plain_date(p, this, args)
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
            ZonedDateTimeNative::TemporalZonedDateTime => {
                Err(self.type_error(p, "Temporal.ZonedDateTime requires new".into()))
            }
            ZonedDateTimeNative::TemporalZonedDateTimeFrom => self.zoned_date_time_from(p, args),
            ZonedDateTimeNative::TemporalZonedDateTimeCompare => {
                self.zoned_date_time_compare(p, args)
            }
            ZonedDateTimeNative::TemporalZonedDateTimeEquals => {
                self.zoned_date_time_equals(p, this, args)
            }
            ZonedDateTimeNative::TemporalZonedDateTimeWith => {
                self.temporal_zoned_date_time_with(p, this, args)
            }
            ZonedDateTimeNative::TemporalZonedDateTimeWithTimeZone => {
                self.zoned_date_time_with_time_zone(p, this, args)
            }
            ZonedDateTimeNative::TemporalZonedDateTimeWithCalendar => {
                self.temporal_zoned_date_time_with_calendar(p, this, args)
            }
            ZonedDateTimeNative::TemporalZonedDateTimeWithPlainTime => {
                self.temporal_zoned_date_time_with_plain_time(p, this, args)
            }
            ZonedDateTimeNative::TemporalZonedDateTimeToInstant => {
                self.temporal_zoned_date_time_to_instant(p, this)
            }
            ZonedDateTimeNative::TemporalZonedDateTimeToPlainDate => {
                self.temporal_zoned_date_time_to_plain_date(p, this)
            }
            ZonedDateTimeNative::TemporalZonedDateTimeToPlainDateTime => {
                self.temporal_zoned_date_time_to_plain_date_time(p, this)
            }
            ZonedDateTimeNative::TemporalZonedDateTimeToPlainTime => {
                self.temporal_zoned_date_time_to_plain_time(p, this)
            }
            ZonedDateTimeNative::TemporalZonedDateTimeValueOf => {
                self.temporal_zoned_date_time_value_of(p, this)
            }
            ZonedDateTimeNative::TemporalZonedDateTimeAdd => {
                self.temporal_zoned_date_time_arithmetic(p, Arithmetic::Add, this, args)
            }
            ZonedDateTimeNative::TemporalZonedDateTimeSubtract => {
                self.temporal_zoned_date_time_arithmetic(p, Arithmetic::Subtract, this, args)
            }
            ZonedDateTimeNative::TemporalZonedDateTimeGetTimeZoneTransition => {
                self.temporal_zoned_date_time_transition(p, this, args)
            }
            ZonedDateTimeNative::TemporalZonedDateTimeStartOfDay => {
                self.temporal_zoned_date_time_start_of_day(p, this)
            }
            ZonedDateTimeNative::TemporalZonedDateTimeRound => {
                self.temporal_zoned_date_time_round(p, this, args)
            }
            ZonedDateTimeNative::TemporalZonedDateTimeUntil => {
                self.temporal_zoned_date_time_difference(p, DifferenceDirection::Until, this, args)
            }
            ZonedDateTimeNative::TemporalZonedDateTimeSince => {
                self.temporal_zoned_date_time_difference(p, DifferenceDirection::Since, this, args)
            }
            ZonedDateTimeNative::TemporalZonedDateTimeToString => {
                self.temporal_zoned_date_time_to_string_method(p, this, args)
            }
            ZonedDateTimeNative::TemporalZonedDateTimeToJSON => {
                self.temporal_zoned_date_time_to_json(p, this)
            }
            ZonedDateTimeNative::TemporalZonedDateTimeToLocaleString => {
                self.temporal_to_locale_string(p, this, args)
            }
        }
    }

    fn temporal_zoned_date_time_field_route(
        &mut self,
        p: &ResidualProgram,
        call: ZonedDateTimeFieldNative,
        this: Value,
    ) -> Result<Value, JsError> {
        match call {
            ZonedDateTimeFieldNative::TemporalZonedDateTimeEpochNanosecondsGetter => {
                self.temporal_zoned_date_time_epoch_nanoseconds_getter(p, this)
            }
            ZonedDateTimeFieldNative::TemporalZonedDateTimeTimeZoneIdGetter => {
                self.temporal_zoned_date_time_time_zone_id_getter(p, this)
            }
            ZonedDateTimeFieldNative::TemporalZonedDateTimeCalendarIdGetter => {
                self.temporal_zoned_date_time_calendar_id_getter(p, this)
            }
            ZonedDateTimeFieldNative::TemporalZonedDateTimeYearGetter => {
                self.temporal_zoned_date_time_year_getter(p, this)
            }
            ZonedDateTimeFieldNative::TemporalZonedDateTimeMonthGetter => {
                self.temporal_zoned_date_time_month_getter(p, this)
            }
        }
    }

    fn temporal_zoned_date_time_more_route(
        &mut self,
        p: &ResidualProgram,
        call: ZonedDateTimeMoreNative,
        this: Value,
    ) -> Result<Value, JsError> {
        match call {
            ZonedDateTimeMoreNative::TemporalZonedDateTimeMonthCodeGetter => {
                self.temporal_zoned_date_time_month_code_getter(p, this)
            }
            ZonedDateTimeMoreNative::TemporalZonedDateTimeDayGetter => {
                self.temporal_zoned_date_time_day_getter(p, this)
            }
            ZonedDateTimeMoreNative::TemporalZonedDateTimeHourGetter => {
                self.temporal_zoned_date_time_hour_getter(p, this)
            }
            ZonedDateTimeMoreNative::TemporalZonedDateTimeMinuteGetter => {
                self.temporal_zoned_date_time_minute_getter(p, this)
            }
            ZonedDateTimeMoreNative::TemporalZonedDateTimeSecondGetter => {
                self.temporal_zoned_date_time_second_getter(p, this)
            }
            ZonedDateTimeMoreNative::TemporalZonedDateTimeMillisecondGetter => {
                self.temporal_zoned_date_time_millisecond_getter(p, this)
            }
            ZonedDateTimeMoreNative::TemporalZonedDateTimeMicrosecondGetter => {
                self.temporal_zoned_date_time_microsecond_getter(p, this)
            }
            ZonedDateTimeMoreNative::TemporalZonedDateTimeNanosecondGetter => {
                self.temporal_zoned_date_time_nanosecond_getter(p, this)
            }
            ZonedDateTimeMoreNative::TemporalZonedDateTimeEraGetter => {
                self.temporal_zoned_date_time_era_getter(p, this)
            }
            ZonedDateTimeMoreNative::TemporalZonedDateTimeEraYearGetter => {
                self.temporal_zoned_date_time_era_year_getter(p, this)
            }
            ZonedDateTimeMoreNative::TemporalZonedDateTimeDayOfWeekGetter => {
                self.temporal_zoned_date_time_day_of_week_getter(p, this)
            }
            ZonedDateTimeMoreNative::TemporalZonedDateTimeDayOfYearGetter => {
                self.temporal_zoned_date_time_day_of_year_getter(p, this)
            }
            ZonedDateTimeMoreNative::TemporalZonedDateTimeWeekOfYearGetter => {
                self.temporal_zoned_date_time_week_of_year_getter(p, this)
            }
            ZonedDateTimeMoreNative::TemporalZonedDateTimeYearOfWeekGetter => {
                self.temporal_zoned_date_time_year_of_week_getter(p, this)
            }
            ZonedDateTimeMoreNative::TemporalZonedDateTimeDaysInWeekGetter => {
                self.temporal_zoned_date_time_days_in_week_getter(p, this)
            }
            ZonedDateTimeMoreNative::TemporalZonedDateTimeDaysInMonthGetter => {
                self.temporal_zoned_date_time_days_in_month_getter(p, this)
            }
            ZonedDateTimeMoreNative::TemporalZonedDateTimeDaysInYearGetter => {
                self.temporal_zoned_date_time_days_in_year_getter(p, this)
            }
            ZonedDateTimeMoreNative::TemporalZonedDateTimeMonthsInYearGetter => {
                self.temporal_zoned_date_time_months_in_year_getter(p, this)
            }
            ZonedDateTimeMoreNative::TemporalZonedDateTimeInLeapYearGetter => {
                self.temporal_zoned_date_time_in_leap_year_getter(p, this)
            }
            ZonedDateTimeMoreNative::TemporalZonedDateTimeEpochMillisecondsGetter => {
                self.temporal_zoned_date_time_epoch_milliseconds_getter(p, this)
            }
            ZonedDateTimeMoreNative::TemporalZonedDateTimeHoursInDayGetter => {
                self.temporal_zoned_date_time_hours_in_day_getter(p, this)
            }
            ZonedDateTimeMoreNative::TemporalZonedDateTimeOffsetGetter => {
                self.temporal_zoned_date_time_offset_getter(p, this)
            }
            ZonedDateTimeMoreNative::TemporalZonedDateTimeOffsetNanosecondsGetter => {
                self.temporal_zoned_date_time_offset_nanoseconds_getter(p, this)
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
                self.temporal_instant_native(p, call, this, args)
            }
        }
    }

    fn temporal_now_route(
        &mut self,
        p: &ResidualProgram,
        call: NowNative,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match call {
            NowNative::TemporalNowInstant
            | NowNative::TemporalNowPlainDateISO
            | NowNative::TemporalNowPlainDateTimeISO
            | NowNative::TemporalNowPlainTimeISO
            | NowNative::TemporalNowTimeZoneId
            | NowNative::TemporalNowZonedDateTimeISO => {
                self.temporal_now_native(p, call, args)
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
                crate::temporal_date_projection::native(self, p, call, this, args)
            }
        }
    }
}
