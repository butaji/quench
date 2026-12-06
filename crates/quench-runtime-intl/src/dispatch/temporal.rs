//! The Temporal natives, grouped by the value family each one serves. Each route hands the natives it does not own to the next.

use crate::intl_prelude::*;

#[quench_macros::ext(TemporalNativeVm)]
impl Vm {
    fn temporal_duration_route(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::TemporalDuration
            | Native::TemporalDurationFrom
            | Native::TemporalDurationCompare
            | Native::TemporalDurationAdd
            | Native::TemporalDurationSubtract
            | Native::TemporalDurationWith
            | Native::TemporalDurationAbs
            | Native::TemporalDurationNegated
            | Native::TemporalDurationTotal
            | Native::TemporalDurationRound
            | Native::TemporalDurationToString
            | Native::TemporalDurationToJSON
            | Native::TemporalDurationValueOf
            | Native::TemporalDurationYearsGetter
            | Native::TemporalDurationMonthsGetter
            | Native::TemporalDurationWeeksGetter
            | Native::TemporalDurationDaysGetter
            | Native::TemporalDurationHoursGetter
            | Native::TemporalDurationMinutesGetter
            | Native::TemporalDurationSecondsGetter
            | Native::TemporalDurationMillisecondsGetter
            | Native::TemporalDurationMicrosecondsGetter
            | Native::TemporalDurationNanosecondsGetter
            | Native::TemporalDurationSignGetter
            | Native::TemporalDurationBlankGetter => {
                self.temporal_duration_native(p, native, this, args)
            }
            _ => self.temporal_plain_date_route(p, native, this, args),
        }
    }

    fn temporal_plain_date_route(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::TemporalPlainDate
            | Native::TemporalPlainDateFrom
            | Native::TemporalPlainDateCompare
            | Native::TemporalPlainDateCalendarIdGetter
            | Native::TemporalPlainDateYearGetter
            | Native::TemporalPlainDateMonthGetter
            | Native::TemporalPlainDateMonthCodeGetter
            | Native::TemporalPlainDateDayGetter
            | Native::TemporalPlainDateEraGetter
            | Native::TemporalPlainDateEraYearGetter
            | Native::TemporalPlainDateDayOfWeekGetter
            | Native::TemporalPlainDateDayOfYearGetter
            | Native::TemporalPlainDateWeekOfYearGetter
            | Native::TemporalPlainDateYearOfWeekGetter
            | Native::TemporalPlainDateDaysInWeekGetter
            | Native::TemporalPlainDateDaysInMonthGetter
            | Native::TemporalPlainDateDaysInYearGetter
            | Native::TemporalPlainDateMonthsInYearGetter
            | Native::TemporalPlainDateInLeapYearGetter => {
                self.temporal_plain_date_native(p, native, this, args)
            }
            _ => self.temporal_plain_date_conversion_route(p, native, this, args),
        }
    }

    fn temporal_plain_date_conversion_route(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::TemporalPlainDateToString
            | Native::TemporalPlainDateToJSON
            | Native::TemporalPlainDateToLocaleString
            | Native::TemporalPlainDateToPlainDateTime
            | Native::TemporalPlainDateToPlainMonthDay
            | Native::TemporalPlainDateToPlainYearMonth
            | Native::TemporalPlainDateToZonedDateTime
            | Native::TemporalPlainDateEquals
            | Native::TemporalPlainDateWith => {
                self.temporal_plain_date_native(p, native, this, args)
            }
            _ => self.temporal_plain_date_more_route(p, native, this, args),
        }
    }

    fn temporal_plain_date_more_route(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::TemporalPlainDateWithCalendar | Native::TemporalPlainDateValueOf => {
                self.temporal_plain_date_native(p, native, this, args)
            }
            Native::TemporalPlainDateAdd | Native::TemporalPlainDateSubtract => {
                self.temporal_plain_date_arithmetic(p, native, this, args)
            }
            Native::TemporalPlainDateUntil | Native::TemporalPlainDateSince => {
                self.temporal_plain_date_difference(p, native, this, args)
            }
            _ => self.temporal_plain_date_time_route(p, native, this, args),
        }
    }

    fn temporal_plain_date_time_route(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::TemporalPlainDateTime
            | Native::TemporalPlainDateTimeFrom
            | Native::TemporalPlainDateTimeCompare
            | Native::TemporalPlainDateTimeAdd
            | Native::TemporalPlainDateTimeSubtract
            | Native::TemporalPlainDateTimeRound
            | Native::TemporalPlainDateTimeUntil
            | Native::TemporalPlainDateTimeSince
            | Native::TemporalPlainDateTimeToString
            | Native::TemporalPlainDateTimeToJSON
            | Native::TemporalPlainDateTimeToPlainDate
            | Native::TemporalPlainDateTimeToPlainTime
            | Native::TemporalPlainDateTimeValueOf
            | Native::TemporalPlainDateTimeToZonedDateTime
            | Native::TemporalPlainDateTimeWith
            | Native::TemporalPlainDateTimeWithCalendar
            | Native::TemporalPlainDateTimeWithPlainTime => {
                self.temporal_plain_date_time_native(p, native, this, args)
            }
            _ => self.temporal_plain_date_time_field_route(p, native, this, args),
        }
    }

    fn temporal_plain_date_time_field_route(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::TemporalPlainDateTimeCalendarIdGetter
            | Native::TemporalPlainDateTimeYearGetter
            | Native::TemporalPlainDateTimeMonthGetter
            | Native::TemporalPlainDateTimeMonthCodeGetter
            | Native::TemporalPlainDateTimeDayGetter
            | Native::TemporalPlainDateTimeEraGetter
            | Native::TemporalPlainDateTimeEraYearGetter
            | Native::TemporalPlainDateTimeDayOfWeekGetter
            | Native::TemporalPlainDateTimeDayOfYearGetter
            | Native::TemporalPlainDateTimeWeekOfYearGetter
            | Native::TemporalPlainDateTimeYearOfWeekGetter => {
                self.temporal_plain_date_time_native(p, native, this, args)
            }
            _ => self.temporal_plain_date_time_more_route(p, native, this, args),
        }
    }

    fn temporal_plain_date_time_more_route(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::TemporalPlainDateTimeDaysInWeekGetter
            | Native::TemporalPlainDateTimeDaysInMonthGetter
            | Native::TemporalPlainDateTimeDaysInYearGetter
            | Native::TemporalPlainDateTimeMonthsInYearGetter
            | Native::TemporalPlainDateTimeInLeapYearGetter
            | Native::TemporalPlainDateTimeHourGetter
            | Native::TemporalPlainDateTimeMinuteGetter
            | Native::TemporalPlainDateTimeSecondGetter
            | Native::TemporalPlainDateTimeMillisecondGetter
            | Native::TemporalPlainDateTimeMicrosecondGetter
            | Native::TemporalPlainDateTimeNanosecondGetter
            | Native::TemporalPlainDateTimeEquals => {
                self.temporal_plain_date_time_native(p, native, this, args)
            }
            _ => self.temporal_plain_time_route(p, native, this, args),
        }
    }

    fn temporal_plain_time_route(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::TemporalPlainTime
            | Native::TemporalPlainTimeFrom
            | Native::TemporalPlainTimeCompare
            | Native::TemporalPlainTimeAdd
            | Native::TemporalPlainTimeSubtract
            | Native::TemporalPlainTimeEquals
            | Native::TemporalPlainTimeHourGetter
            | Native::TemporalPlainTimeMinuteGetter
            | Native::TemporalPlainTimeSecondGetter
            | Native::TemporalPlainTimeMillisecondGetter
            | Native::TemporalPlainTimeMicrosecondGetter
            | Native::TemporalPlainTimeNanosecondGetter => {
                self.temporal_plain_time_native(p, native, this, args)
            }
            Native::TemporalPlainTimeValueOf => {
                self.temporal_plain_time_native(p, native, this, args)
            }
            Native::TemporalPlainTimeRound
            | Native::TemporalPlainTimeUntil
            | Native::TemporalPlainTimeSince
            | Native::TemporalPlainTimeToString
            | Native::TemporalPlainTimeToJSON
            | Native::TemporalPlainTimeWith => {
                self.temporal_plain_time_native(p, native, this, args)
            }
            _ => self.temporal_calendar_projection_route(p, native, this, args),
        }
    }

    fn temporal_calendar_projection_route(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::TemporalPlainMonthDay
            | Native::TemporalPlainMonthDayFrom
            | Native::TemporalPlainMonthDayCompare
            | Native::TemporalPlainMonthDayCalendarIdGetter
            | Native::TemporalPlainMonthDayDayGetter
            | Native::TemporalPlainMonthDayMonthCodeGetter
            | Native::TemporalPlainMonthDayEquals
            | Native::TemporalPlainMonthDayToPlainDate
            | Native::TemporalPlainMonthDayWith
            | Native::TemporalPlainMonthDayValueOf
            | Native::TemporalPlainYearMonth
            | Native::TemporalPlainYearMonthFrom
            | Native::TemporalPlainYearMonthCompare
            | Native::TemporalPlainYearMonthCalendarIdGetter
            | Native::TemporalPlainYearMonthYearGetter
            | Native::TemporalPlainYearMonthMonthGetter
            | Native::TemporalPlainYearMonthMonthCodeGetter
            | Native::TemporalPlainYearMonthEraGetter
            | Native::TemporalPlainYearMonthEraYearGetter
            | Native::TemporalPlainYearMonthReferenceISODayGetter
            | Native::TemporalPlainYearMonthDaysInMonthGetter
            | Native::TemporalPlainYearMonthDaysInYearGetter
            | Native::TemporalPlainYearMonthMonthsInYearGetter
            | Native::TemporalPlainYearMonthInLeapYearGetter
            | Native::TemporalPlainYearMonthEquals => {
                self.temporal_calendar_projection_native(p, native, this, args)
            }
            _ => self.temporal_calendar_projection_arithmetic_route(p, native, this, args),
        }
    }

    fn temporal_calendar_projection_arithmetic_route(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::TemporalPlainYearMonthAdd
            | Native::TemporalPlainYearMonthSubtract
            | Native::TemporalPlainYearMonthUntil => {
                self.temporal_calendar_projection_native(p, native, this, args)
            }
            _ => self.temporal_calendar_projection_more_route(p, native, this, args),
        }
    }

    fn temporal_calendar_projection_more_route(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::TemporalPlainYearMonthSince
            | Native::TemporalPlainYearMonthWith
            | Native::TemporalPlainYearMonthValueOf
            | Native::TemporalPlainYearMonthToPlainDate => {
                self.temporal_calendar_projection_native(p, native, this, args)
            }
            _ => self.temporal_zoned_date_time_route(p, native, this, args),
        }
    }

    fn temporal_zoned_date_time_route(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::TemporalZonedDateTime
            | Native::TemporalZonedDateTimeFrom
            | Native::TemporalZonedDateTimeCompare
            | Native::TemporalZonedDateTimeEquals
            | Native::TemporalZonedDateTimeWith
            | Native::TemporalZonedDateTimeWithTimeZone
            | Native::TemporalZonedDateTimeWithCalendar
            | Native::TemporalZonedDateTimeWithPlainTime
            | Native::TemporalZonedDateTimeToInstant
            | Native::TemporalZonedDateTimeToPlainDate
            | Native::TemporalZonedDateTimeToPlainDateTime
            | Native::TemporalZonedDateTimeToPlainTime
            | Native::TemporalZonedDateTimeValueOf
            | Native::TemporalZonedDateTimeAdd
            | Native::TemporalZonedDateTimeSubtract
            | Native::TemporalZonedDateTimeGetTimeZoneTransition
            | Native::TemporalZonedDateTimeStartOfDay
            | Native::TemporalZonedDateTimeRound
            | Native::TemporalZonedDateTimeUntil
            | Native::TemporalZonedDateTimeSince
            | Native::TemporalZonedDateTimeToString
            | Native::TemporalZonedDateTimeToJSON
            | Native::TemporalZonedDateTimeToLocaleString => {
                self.temporal_zoned_date_time_native(p, native, this, args)
            }
            _ => self.temporal_zoned_date_time_field_route(p, native, this, args),
        }
    }

    fn temporal_zoned_date_time_field_route(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::TemporalZonedDateTimeEpochNanosecondsGetter
            | Native::TemporalZonedDateTimeTimeZoneIdGetter
            | Native::TemporalZonedDateTimeCalendarIdGetter
            | Native::TemporalZonedDateTimeYearGetter
            | Native::TemporalZonedDateTimeMonthGetter => {
                self.temporal_zoned_date_time_native(p, native, this, args)
            }
            _ => self.temporal_zoned_date_time_more_route(p, native, this, args),
        }
    }

    fn temporal_zoned_date_time_more_route(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::TemporalZonedDateTimeMonthCodeGetter
            | Native::TemporalZonedDateTimeDayGetter
            | Native::TemporalZonedDateTimeHourGetter
            | Native::TemporalZonedDateTimeMinuteGetter
            | Native::TemporalZonedDateTimeSecondGetter
            | Native::TemporalZonedDateTimeMillisecondGetter
            | Native::TemporalZonedDateTimeMicrosecondGetter
            | Native::TemporalZonedDateTimeNanosecondGetter
            | Native::TemporalZonedDateTimeEraGetter
            | Native::TemporalZonedDateTimeEraYearGetter
            | Native::TemporalZonedDateTimeDayOfWeekGetter
            | Native::TemporalZonedDateTimeDayOfYearGetter
            | Native::TemporalZonedDateTimeWeekOfYearGetter
            | Native::TemporalZonedDateTimeYearOfWeekGetter
            | Native::TemporalZonedDateTimeDaysInWeekGetter
            | Native::TemporalZonedDateTimeDaysInMonthGetter
            | Native::TemporalZonedDateTimeDaysInYearGetter
            | Native::TemporalZonedDateTimeMonthsInYearGetter
            | Native::TemporalZonedDateTimeInLeapYearGetter
            | Native::TemporalZonedDateTimeEpochMillisecondsGetter
            | Native::TemporalZonedDateTimeHoursInDayGetter
            | Native::TemporalZonedDateTimeOffsetGetter
            | Native::TemporalZonedDateTimeOffsetNanosecondsGetter => {
                self.temporal_zoned_date_time_native(p, native, this, args)
            }
            _ => self.temporal_instant_route(p, native, this, args),
        }
    }

    fn temporal_instant_route(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::TemporalInstant
            | Native::TemporalInstantFrom
            | Native::TemporalInstantCompare
            | Native::TemporalInstantFromEpochMilliseconds
            | Native::TemporalInstantFromEpochNanoseconds
            | Native::TemporalInstantEpochNanosecondsGetter
            | Native::TemporalInstantEpochMillisecondsGetter
            | Native::TemporalInstantToString
            | Native::TemporalInstantToJSON
            | Native::TemporalInstantValueOf
            | Native::TemporalInstantEquals
            | Native::TemporalInstantAdd
            | Native::TemporalInstantSubtract
            | Native::TemporalInstantRound
            | Native::TemporalInstantSince
            | Native::TemporalInstantUntil
            | Native::TemporalInstantToZonedDateTimeISO => {
                self.temporal_instant_native(p, native, this, args)
            }
            _ => self.temporal_now_route(p, native, this, args),
        }
    }

    fn temporal_now_route(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::TemporalNowInstant
            | Native::TemporalNowPlainDateISO
            | Native::TemporalNowPlainDateTimeISO
            | Native::TemporalNowPlainTimeISO
            | Native::TemporalNowTimeZoneId
            | Native::TemporalNowZonedDateTimeISO => self.temporal_now_native(p, native, args),
            _ => self.temporal_projection_route(p, native, this, args),
        }
    }

    fn temporal_projection_route(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::TemporalPlainMonthDayToString
            | Native::TemporalPlainMonthDayToJSON
            | Native::TemporalPlainMonthDayToLocaleString
            | Native::TemporalPlainYearMonthToString
            | Native::TemporalPlainYearMonthToJSON
            | Native::TemporalPlainYearMonthToLocaleString => {
                crate::temporal_date_projection::native(self, p, native, this, args)
            }
            _ => unreachable!("not an Intl or Temporal native: {native:?}"),
        }
    }
}
