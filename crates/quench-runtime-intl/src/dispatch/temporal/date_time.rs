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
                let constructor = self.temporal_intrinsic(p, "PlainDateTime")?;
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
        let getter = match call {
            PlainDateTimeFieldNative::TemporalPlainDateTimeCalendarIdGetter => CalendarGetter::CalendarId,
            PlainDateTimeFieldNative::TemporalPlainDateTimeYearGetter => CalendarGetter::Year,
            PlainDateTimeFieldNative::TemporalPlainDateTimeMonthGetter => CalendarGetter::Month,
            PlainDateTimeFieldNative::TemporalPlainDateTimeMonthCodeGetter => CalendarGetter::MonthCode,
            PlainDateTimeFieldNative::TemporalPlainDateTimeDayGetter => CalendarGetter::Day,
            PlainDateTimeFieldNative::TemporalPlainDateTimeEraGetter => CalendarGetter::Era,
            PlainDateTimeFieldNative::TemporalPlainDateTimeEraYearGetter => CalendarGetter::EraYear,
            PlainDateTimeFieldNative::TemporalPlainDateTimeDayOfWeekGetter => CalendarGetter::DayOfWeek,
            PlainDateTimeFieldNative::TemporalPlainDateTimeDayOfYearGetter => CalendarGetter::DayOfYear,
            PlainDateTimeFieldNative::TemporalPlainDateTimeWeekOfYearGetter => CalendarGetter::WeekOfYear,
            PlainDateTimeFieldNative::TemporalPlainDateTimeYearOfWeekGetter => CalendarGetter::YearOfWeek,
        };
        self.calendar_getter(p, this, getter, Self::temporal_plain_date_time_view)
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
            _ => self.temporal_plain_date_time_more_route_getters(p, call, this),
        }
    }

    fn temporal_plain_date_time_more_route_getters(
        &mut self,
        p: &ResidualProgram,
        call: PlainDateTimeMoreNative,
        this: Value,
    ) -> Result<Value, JsError> {
        let getter = match call {
            PlainDateTimeMoreNative::TemporalPlainDateTimeDaysInWeekGetter => CalendarGetter::DaysInWeek,
            PlainDateTimeMoreNative::TemporalPlainDateTimeDaysInMonthGetter => CalendarGetter::DaysInMonth,
            PlainDateTimeMoreNative::TemporalPlainDateTimeDaysInYearGetter => CalendarGetter::DaysInYear,
            PlainDateTimeMoreNative::TemporalPlainDateTimeMonthsInYearGetter => CalendarGetter::MonthsInYear,
            PlainDateTimeMoreNative::TemporalPlainDateTimeInLeapYearGetter => CalendarGetter::InLeapYear,
            PlainDateTimeMoreNative::TemporalPlainDateTimeHourGetter => {
                return self.temporal_plain_date_time_clock_getter(p, this, 0);
            }
            PlainDateTimeMoreNative::TemporalPlainDateTimeMinuteGetter => {
                return self.temporal_plain_date_time_clock_getter(p, this, 1);
            }
            PlainDateTimeMoreNative::TemporalPlainDateTimeSecondGetter => {
                return self.temporal_plain_date_time_clock_getter(p, this, 2);
            }
            PlainDateTimeMoreNative::TemporalPlainDateTimeMillisecondGetter => {
                return self.temporal_plain_date_time_clock_getter(p, this, 3);
            }
            PlainDateTimeMoreNative::TemporalPlainDateTimeMicrosecondGetter => {
                return self.temporal_plain_date_time_clock_getter(p, this, 4);
            }
            PlainDateTimeMoreNative::TemporalPlainDateTimeNanosecondGetter => {
                return self.temporal_plain_date_time_clock_getter(p, this, 5);
            }
            _ => unreachable!("the route families before this one route their natives"),
        };
        self.calendar_getter(p, this, getter, Self::temporal_plain_date_time_view)
    }
}
