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
            _ => temporal_plain_date_time_week_getter(call),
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
        if let Some(index) = temporal_plain_date_time_clock_index(call) {
            return self.temporal_plain_date_time_clock_getter(p, this, index);
        }
        let getter = match call {
            PlainDateTimeMoreNative::TemporalPlainDateTimeDaysInWeekGetter => CalendarGetter::DaysInWeek,
            PlainDateTimeMoreNative::TemporalPlainDateTimeDaysInMonthGetter => CalendarGetter::DaysInMonth,
            PlainDateTimeMoreNative::TemporalPlainDateTimeDaysInYearGetter => CalendarGetter::DaysInYear,
            PlainDateTimeMoreNative::TemporalPlainDateTimeMonthsInYearGetter => CalendarGetter::MonthsInYear,
            PlainDateTimeMoreNative::TemporalPlainDateTimeInLeapYearGetter => CalendarGetter::InLeapYear,
            _ => unreachable!("the route families before this one route their natives"),
        };
        self.calendar_getter(p, this, getter, Self::temporal_plain_date_time_view)
    }
}

/// The calendar getter of a week-based field, routed from the field family.
fn temporal_plain_date_time_week_getter(call: PlainDateTimeFieldNative) -> CalendarGetter {
    match call {
        PlainDateTimeFieldNative::TemporalPlainDateTimeDayOfWeekGetter => CalendarGetter::DayOfWeek,
        PlainDateTimeFieldNative::TemporalPlainDateTimeDayOfYearGetter => CalendarGetter::DayOfYear,
        PlainDateTimeFieldNative::TemporalPlainDateTimeWeekOfYearGetter => CalendarGetter::WeekOfYear,
        PlainDateTimeFieldNative::TemporalPlainDateTimeYearOfWeekGetter => CalendarGetter::YearOfWeek,
        _ => unreachable!("the field getters before this one route their natives"),
    }
}

/// Positions of the clock fields within a PlainDateTime's time slots.
const CLOCK_HOUR: usize = 0;
const CLOCK_MINUTE: usize = 1;
const CLOCK_SECOND: usize = 2;
const CLOCK_MILLISECOND: usize = 3;
const CLOCK_MICROSECOND: usize = 4;
const CLOCK_NANOSECOND: usize = 5;

/// The time-slot index of a clock getter, or `None` for a calendar getter.
fn temporal_plain_date_time_clock_index(call: PlainDateTimeMoreNative) -> Option<usize> {
    Some(match call {
        PlainDateTimeMoreNative::TemporalPlainDateTimeHourGetter => CLOCK_HOUR,
        PlainDateTimeMoreNative::TemporalPlainDateTimeMinuteGetter => CLOCK_MINUTE,
        PlainDateTimeMoreNative::TemporalPlainDateTimeSecondGetter => CLOCK_SECOND,
        PlainDateTimeMoreNative::TemporalPlainDateTimeMillisecondGetter => CLOCK_MILLISECOND,
        PlainDateTimeMoreNative::TemporalPlainDateTimeMicrosecondGetter => CLOCK_MICROSECOND,
        PlainDateTimeMoreNative::TemporalPlainDateTimeNanosecondGetter => CLOCK_NANOSECOND,
        _ => return None,
    })
}
