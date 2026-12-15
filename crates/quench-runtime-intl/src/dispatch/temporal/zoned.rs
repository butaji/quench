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
            ZonedDateTimeNative::Time => {
                Err(self.type_error(p, "Temporal.ZonedDateTime requires new".into()))
            }
            ZonedDateTimeNative::TimeFrom => self.zoned_date_time_from(p, args),
            ZonedDateTimeNative::TimeCompare => {
                self.zoned_date_time_compare(p, args)
            }
            ZonedDateTimeNative::TimeEquals => {
                self.zoned_date_time_equals(p, this, args)
            }
            ZonedDateTimeNative::TimeWith => {
                self.temporal_zoned_date_time_with(p, this, args)
            }
            ZonedDateTimeNative::TimeWithTimeZone => {
                self.zoned_date_time_with_time_zone(p, this, args)
            }
            ZonedDateTimeNative::TimeWithCalendar => {
                self.temporal_zoned_date_time_with_calendar(p, this, args)
            }
            ZonedDateTimeNative::TimeWithPlainTime => {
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
            ZonedDateTimeNative::TimeToInstant => {
                self.temporal_zoned_date_time_to_instant(p, this)
            }
            ZonedDateTimeNative::TimeToPlainDate => {
                self.temporal_zoned_date_time_to_plain_date(p, this)
            }
            ZonedDateTimeNative::TimeToPlainDateTime => {
                self.temporal_zoned_date_time_to_plain_date_time(p, this)
            }
            ZonedDateTimeNative::TimeToPlainTime => {
                self.temporal_zoned_date_time_to_plain_time(p, this)
            }
            ZonedDateTimeNative::TimeValueOf => {
                self.temporal_zoned_date_time_value_of(p, this)
            }
            ZonedDateTimeNative::TimeAdd => {
                self.temporal_zoned_date_time_arithmetic(p, Arithmetic::Add, this, args)
            }
            ZonedDateTimeNative::TimeSubtract => {
                self.temporal_zoned_date_time_arithmetic(p, Arithmetic::Subtract, this, args)
            }
            ZonedDateTimeNative::TimeGetTimeZoneTransition => {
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
            ZonedDateTimeNative::TimeStartOfDay => {
                self.temporal_zoned_date_time_start_of_day(p, this)
            }
            ZonedDateTimeNative::TimeRound => {
                self.temporal_zoned_date_time_round(p, this, args)
            }
            ZonedDateTimeNative::TimeUntil => {
                self.temporal_zoned_date_time_difference(p, DifferenceDirection::Until, this, args)
            }
            ZonedDateTimeNative::TimeSince => {
                self.temporal_zoned_date_time_difference(p, DifferenceDirection::Since, this, args)
            }
            ZonedDateTimeNative::TimeToString => {
                self.temporal_zoned_date_time_to_string_method(p, this, args)
            }
            ZonedDateTimeNative::TimeToJSON => {
                self.temporal_zoned_date_time_to_json(p, this)
            }
            ZonedDateTimeNative::TimeToLocaleString => {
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
            ZonedDateTimeFieldNative::EpochNanoseconds => {
                self.temporal_zoned_date_time_epoch_nanoseconds_getter(p, this)
            }
            ZonedDateTimeFieldNative::TimeZoneId => {
                self.temporal_zoned_date_time_time_zone_id_getter(p, this)
            }
            ZonedDateTimeFieldNative::CalendarId => self
                .calendar_getter(
                    p,
                    this,
                    CalendarGetter::CalendarId,
                    Self::temporal_zoned_date_time_view,
                ),
            ZonedDateTimeFieldNative::Year => self.calendar_getter(
                p,
                this,
                CalendarGetter::Year,
                Self::temporal_zoned_date_time_view,
            ),
            ZonedDateTimeFieldNative::Month => self.calendar_getter(
                p,
                this,
                CalendarGetter::Month,
                Self::temporal_zoned_date_time_view,
            ),
        }
    }

    fn temporal_zoned_date_time_more_route(
        &mut self,
        p: &ResidualProgram,
        call: ZonedDateTimeMoreNative,
        this: Value,
    ) -> Result<Value, JsError> {
        match call {
            ZonedDateTimeMoreNative::EpochMilliseconds => {
                self.temporal_zoned_date_time_epoch_milliseconds_getter(p, this)
            }
            ZonedDateTimeMoreNative::HoursInDay => {
                self.temporal_zoned_date_time_hours_in_day_getter(p, this)
            }
            ZonedDateTimeMoreNative::Offset => {
                self.temporal_zoned_date_time_offset_getter(p, this)
            }
            ZonedDateTimeMoreNative::OffsetNanoseconds => {
                self.temporal_zoned_date_time_offset_nanoseconds_getter(p, this)
            }
            _ => match zoned_clock_index(call) {
                Some(index) => self.zoned_clock_field(p, this, index),
                None => self.temporal_zoned_date_time_calendar_route(p, call, this),
            },
        }
    }

    fn temporal_zoned_date_time_calendar_route(
        &mut self,
        p: &ResidualProgram,
        call: ZonedDateTimeMoreNative,
        this: Value,
    ) -> Result<Value, JsError> {
        let getter = calendar_date_getter(call)
            .or_else(|| calendar_period_getter(call))
            .unwrap_or_else(|| {
                unreachable!("the route families before this one route their natives")
            });
        self.calendar_getter(p, this, getter, Self::temporal_zoned_date_time_view)
    }
}

/// The clock field positions of `clock_fields`, in its order.
const CLOCK_HOUR: usize = 0;
const CLOCK_MINUTE: usize = 1;
const CLOCK_SECOND: usize = 2;
const CLOCK_MILLISECOND: usize = 3;
const CLOCK_MICROSECOND: usize = 4;
const CLOCK_NANOSECOND: usize = 5;

/// The clock field position a `ZonedDateTime` clock getter reads, if it is one.
fn zoned_clock_index(call: ZonedDateTimeMoreNative) -> Option<usize> {
    Some(match call {
        ZonedDateTimeMoreNative::Hour => CLOCK_HOUR,
        ZonedDateTimeMoreNative::Minute => CLOCK_MINUTE,
        ZonedDateTimeMoreNative::Second => CLOCK_SECOND,
        ZonedDateTimeMoreNative::Millisecond => CLOCK_MILLISECOND,
        ZonedDateTimeMoreNative::Microsecond => CLOCK_MICROSECOND,
        ZonedDateTimeMoreNative::Nanosecond => CLOCK_NANOSECOND,
        _ => return None,
    })
}

/// The calendar getter of a date-part `ZonedDateTime` getter.
fn calendar_date_getter(call: ZonedDateTimeMoreNative) -> Option<CalendarGetter> {
    Some(match call {
        ZonedDateTimeMoreNative::MonthCode => CalendarGetter::MonthCode,
        ZonedDateTimeMoreNative::Day => CalendarGetter::Day,
        ZonedDateTimeMoreNative::Era => CalendarGetter::Era,
        ZonedDateTimeMoreNative::EraYear => CalendarGetter::EraYear,
        _ => return None,
    })
}

/// The calendar getter of a period-part `ZonedDateTime` getter.
fn calendar_period_getter(call: ZonedDateTimeMoreNative) -> Option<CalendarGetter> {
    Some(match call {
        ZonedDateTimeMoreNative::DayOfWeek => CalendarGetter::DayOfWeek,
        ZonedDateTimeMoreNative::DayOfYear => CalendarGetter::DayOfYear,
        ZonedDateTimeMoreNative::WeekOfYear => {
            CalendarGetter::WeekOfYear
        }
        ZonedDateTimeMoreNative::YearOfWeek => {
            CalendarGetter::YearOfWeek
        }
        ZonedDateTimeMoreNative::DaysInWeek => {
            CalendarGetter::DaysInWeek
        }
        ZonedDateTimeMoreNative::DaysInMonth => {
            CalendarGetter::DaysInMonth
        }
        ZonedDateTimeMoreNative::DaysInYear => {
            CalendarGetter::DaysInYear
        }
        ZonedDateTimeMoreNative::MonthsInYear => {
            CalendarGetter::MonthsInYear
        }
        ZonedDateTimeMoreNative::InLeapYear => {
            CalendarGetter::InLeapYear
        }
        _ => return None,
    })
}
