//! Temporal routes of the calendar family: each family's natives, matched by member.

use super::*;

#[quench_macros::ext(TemporalCalendarRoutes)]
impl Vm {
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
            _ => self.temporal_calendar_projection_route_methods_2(p, call, this, args),
        }
    }

    fn temporal_calendar_projection_route_methods_2(
        &mut self,
        p: &ResidualProgram,
        call: CalendarProjectionNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match call {
            CalendarProjectionNative::TemporalPlainYearMonthCompare => {
                self.plain_year_month_compare(p, args)
            }
            CalendarProjectionNative::TemporalPlainYearMonthEquals => {
                self.plain_year_month_equals(p, this, args)
            }
            _ => self.temporal_calendar_projection_route_getters(p, call, this),
        }
    }

    fn temporal_calendar_projection_route_getters(
        &mut self,
        p: &ResidualProgram,
        call: CalendarProjectionNative,
        this: Value,
    ) -> Result<Value, JsError> {
        match call {
            CalendarProjectionNative::TemporalPlainMonthDayCalendarIdGetter => {
                self.plain_month_day_calendar_id(p, this)
            }
            CalendarProjectionNative::TemporalPlainMonthDayDayGetter => {
                self.plain_month_day_day(p, this)
            }
            CalendarProjectionNative::TemporalPlainMonthDayMonthCodeGetter => {
                self.plain_month_day_month_code(p, this)
            }
            CalendarProjectionNative::TemporalPlainYearMonthReferenceISODayGetter => {
                self.plain_year_month_reference_iso_day(p, this)
            }
            _ => self.temporal_plain_year_month_calendar_route(p, call, this),
        }
    }

    fn temporal_plain_year_month_calendar_route(
        &mut self,
        p: &ResidualProgram,
        call: CalendarProjectionNative,
        this: Value,
    ) -> Result<Value, JsError> {
        let getter = match call {
            CalendarProjectionNative::TemporalPlainYearMonthCalendarIdGetter => CalendarGetter::CalendarId,
            CalendarProjectionNative::TemporalPlainYearMonthYearGetter => CalendarGetter::Year,
            CalendarProjectionNative::TemporalPlainYearMonthMonthGetter => CalendarGetter::Month,
            CalendarProjectionNative::TemporalPlainYearMonthMonthCodeGetter => CalendarGetter::MonthCode,
            CalendarProjectionNative::TemporalPlainYearMonthEraGetter => CalendarGetter::Era,
            _ => Self::plain_year_month_length_getter(call),
        };
        self.calendar_getter(p, this, getter, Self::plain_year_month_calendar_view)
    }

    /// The getter a `PlainYearMonth` era or length native reads, past the identity, field and era getters.
    fn plain_year_month_length_getter(call: CalendarProjectionNative) -> CalendarGetter {
        match call {
            CalendarProjectionNative::TemporalPlainYearMonthEraYearGetter => CalendarGetter::EraYear,
            CalendarProjectionNative::TemporalPlainYearMonthDaysInMonthGetter => CalendarGetter::DaysInMonth,
            CalendarProjectionNative::TemporalPlainYearMonthDaysInYearGetter => CalendarGetter::DaysInYear,
            CalendarProjectionNative::TemporalPlainYearMonthMonthsInYearGetter => CalendarGetter::MonthsInYear,
            CalendarProjectionNative::TemporalPlainYearMonthInLeapYearGetter => CalendarGetter::InLeapYear,
            _ => unreachable!("the route families before this one route their natives"),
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
}
