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
            CalendarProjectionNative::MonthDay
            | CalendarProjectionNative::YearMonth => {
                Err(self.incompatible_calendar_receiver(p))
            }
            CalendarProjectionNative::MonthDayFrom => {
                self.plain_month_day_from(p, args)
            }
            CalendarProjectionNative::MonthDayCompare => {
                self.plain_month_day_compare(p, args)
            }
            CalendarProjectionNative::MonthDayEquals => {
                self.plain_month_day_equals(p, this, args)
            }
            CalendarProjectionNative::MonthDayToPlainDate => {
                self.plain_month_day_to_plain_date(p, this, args)
            }
            CalendarProjectionNative::MonthDayWith => {
                self.plain_month_day_with(p, this, args)
            }
            CalendarProjectionNative::MonthDayValueOf => {
                self.plain_month_day_value_of(p, this)
            }
            CalendarProjectionNative::YearMonthFrom => {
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
            CalendarProjectionNative::YearMonthCompare => {
                self.plain_year_month_compare(p, args)
            }
            CalendarProjectionNative::YearMonthEquals => {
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
            CalendarProjectionNative::MonthDayCalendarIdGetter => {
                self.plain_month_day_calendar_id(p, this)
            }
            CalendarProjectionNative::MonthDayDayGetter => {
                self.plain_month_day_day(p, this)
            }
            CalendarProjectionNative::MonthDayMonthCodeGetter => {
                self.plain_month_day_month_code(p, this)
            }
            CalendarProjectionNative::YearMonthReferenceISODayGetter => {
                self.plain_year_month_reference_iso_day(p, this)
            }
            _ => self.calendar_route(
                p,
                PLAIN_YEAR_MONTH_CALENDAR_ROWS,
                call,
                this,
                Self::plain_year_month_calendar_view,
            ),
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
            CalendarProjectionArithmeticNative::Add => {
                self.plain_year_month_add(p, this, args, Arithmetic::Add)
            }
            CalendarProjectionArithmeticNative::Subtract => {
                self.plain_year_month_add(p, this, args, Arithmetic::Subtract)
            }
            CalendarProjectionArithmeticNative::Until => {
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
            CalendarProjectionMoreNative::Since => {
                self.plain_year_month_difference(p, this, args, DifferenceDirection::Since)
            }
            CalendarProjectionMoreNative::With => {
                self.plain_year_month_with(p, this, args)
            }
            CalendarProjectionMoreNative::ValueOf => {
                self.plain_year_month_value_of(p, this)
            }
            CalendarProjectionMoreNative::ToPlainDate => {
                self.plain_year_month_to_plain_date(p, this, args)
            }
        }
    }
}
