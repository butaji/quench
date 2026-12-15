//! Temporal routes of the date-time family: each family's natives, matched by member.

use super::*;

#[quench_macros::ext(TemporalDateTimeRoutes)]
impl Vm {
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
            _ => self.temporal_plain_date_time_route_methods_2(p, call, this, args),
        }
    }

    fn temporal_plain_date_time_route_methods_2(
        &mut self,
        p: &ResidualProgram,
        call: PlainDateTimeNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match call {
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
            _ => self.temporal_plain_date_time_route_methods_3(p, call, this, args),
        }
    }

    fn temporal_plain_date_time_route_methods_3(
        &mut self,
        p: &ResidualProgram,
        call: PlainDateTimeNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match call {
            PlainDateTimeNative::TemporalPlainDateTimeWithPlainTime => {
                self.temporal_plain_date_time_with_plain_time(p, this, args)
            }
            _ => unreachable!("the route families before this one route their natives"),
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
            _ => self.temporal_plain_date_time_field_route_getters_2(p, call, this),
        }
    }

    fn temporal_plain_date_time_field_route_getters_2(
        &mut self,
        p: &ResidualProgram,
        call: PlainDateTimeFieldNative,
        this: Value,
    ) -> Result<Value, JsError> {
        match call {
            PlainDateTimeFieldNative::TemporalPlainDateTimeDayOfYearGetter => {
                self.temporal_plain_date_time_day_of_year_getter(p, this)
            }
            PlainDateTimeFieldNative::TemporalPlainDateTimeWeekOfYearGetter => {
                self.temporal_plain_date_time_week_of_year_getter(p, this)
            }
            PlainDateTimeFieldNative::TemporalPlainDateTimeYearOfWeekGetter => {
                self.temporal_plain_date_time_year_of_week_getter(p, this)
            }
            _ => unreachable!("the route families before this one route their natives"),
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
            PlainDateTimeMoreNative::TemporalPlainDateTimeEquals => {
                self.temporal_plain_date_time_equals(p, this, args)
            }
            _ => self.temporal_plain_date_time_more_route_getters(p, call, this, args),
        }
    }

    fn temporal_plain_date_time_more_route_getters(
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
            _ => self.temporal_plain_date_time_more_route_getters_2(p, call, this, args),
        }
    }

    fn temporal_plain_date_time_more_route_getters_2(
        &mut self,
        p: &ResidualProgram,
        call: PlainDateTimeMoreNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match call {
            PlainDateTimeMoreNative::TemporalPlainDateTimeMillisecondGetter => {
                self.temporal_plain_date_time_millisecond_getter(p, this)
            }
            PlainDateTimeMoreNative::TemporalPlainDateTimeMicrosecondGetter => {
                self.temporal_plain_date_time_microsecond_getter(p, this)
            }
            PlainDateTimeMoreNative::TemporalPlainDateTimeNanosecondGetter => {
                self.temporal_plain_date_time_nanosecond_getter(p, this)
            }
            _ => unreachable!("the route families before this one route their natives"),
        }
    }
}
