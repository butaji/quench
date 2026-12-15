//! Temporal routes of the zoned family: each family's natives, matched by member.

use super::*;

#[quench_macros::ext(TemporalZonedRoutes)]
impl Vm {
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
            _ => self.temporal_zoned_date_time_route_methods_2(p, call, this, args),
        }
    }

    fn temporal_zoned_date_time_route_methods_2(
        &mut self,
        p: &ResidualProgram,
        call: ZonedDateTimeNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match call {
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
            _ => self.temporal_zoned_date_time_route_methods_3(p, call, this, args),
        }
    }

    fn temporal_zoned_date_time_route_methods_3(
        &mut self,
        p: &ResidualProgram,
        call: ZonedDateTimeNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match call {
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
            _ => unreachable!("the route families before this one route their natives"),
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
            _ => self.temporal_zoned_date_time_more_route_getters_2(p, call, this),
        }
    }

    fn temporal_zoned_date_time_more_route_getters_2(
        &mut self,
        p: &ResidualProgram,
        call: ZonedDateTimeMoreNative,
        this: Value,
    ) -> Result<Value, JsError> {
        match call {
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
            _ => self.temporal_zoned_date_time_more_route_getters_3(p, call, this),
        }
    }

    fn temporal_zoned_date_time_more_route_getters_3(
        &mut self,
        p: &ResidualProgram,
        call: ZonedDateTimeMoreNative,
        this: Value,
    ) -> Result<Value, JsError> {
        match call {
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
            _ => unreachable!("the route families before this one route their natives"),
        }
    }
}
