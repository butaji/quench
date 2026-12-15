//! Temporal routes of the date family: each family's natives, matched by member.

use super::*;

#[quench_macros::ext(TemporalDateRoutes)]
impl Vm {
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
                let constructor = self.temporal_intrinsic(p, "PlainDate")?;
                self.temporal_plain_date_from(p, constructor, args)
            }
            PlainDateNative::TemporalPlainDateCompare => self.temporal_plain_date_compare(p, args),
            _ => self.temporal_plain_date_route_getters(p, call, this),
        }
    }

    fn temporal_plain_date_route_getters(
        &mut self,
        p: &ResidualProgram,
        call: PlainDateNative,
        this: Value,
    ) -> Result<Value, JsError> {
        let getter = match call {
            PlainDateNative::TemporalPlainDateCalendarIdGetter => CalendarGetter::CalendarId,
            PlainDateNative::TemporalPlainDateYearGetter => CalendarGetter::Year,
            PlainDateNative::TemporalPlainDateMonthGetter => CalendarGetter::Month,
            PlainDateNative::TemporalPlainDateMonthCodeGetter => CalendarGetter::MonthCode,
            PlainDateNative::TemporalPlainDateDayGetter => CalendarGetter::Day,
            PlainDateNative::TemporalPlainDateEraGetter => CalendarGetter::Era,
            PlainDateNative::TemporalPlainDateEraYearGetter => CalendarGetter::EraYear,
            PlainDateNative::TemporalPlainDateDayOfWeekGetter => CalendarGetter::DayOfWeek,
            PlainDateNative::TemporalPlainDateDayOfYearGetter => CalendarGetter::DayOfYear,
            _ => temporal_plain_date_week_getter(call),
        };
        self.calendar_getter(p, this, getter, Self::temporal_plain_date_view)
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
            _ => self.temporal_plain_date_conversion_route_methods_2(p, call, this, args),
        }
    }

    fn temporal_plain_date_conversion_route_methods_2(
        &mut self,
        p: &ResidualProgram,
        call: PlainDateConversionNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match call {
            PlainDateConversionNative::TemporalPlainDateWith => {
                self.temporal_plain_date_with(p, this, args)
            }
            _ => unreachable!("the route families before this one route their natives"),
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
}

/// The calendar getter of a week or month-span field, routed from the field getters.
fn temporal_plain_date_week_getter(call: PlainDateNative) -> CalendarGetter {
    match call {
        PlainDateNative::TemporalPlainDateWeekOfYearGetter => CalendarGetter::WeekOfYear,
        PlainDateNative::TemporalPlainDateYearOfWeekGetter => CalendarGetter::YearOfWeek,
        PlainDateNative::TemporalPlainDateDaysInWeekGetter => CalendarGetter::DaysInWeek,
        PlainDateNative::TemporalPlainDateDaysInMonthGetter => CalendarGetter::DaysInMonth,
        PlainDateNative::TemporalPlainDateDaysInYearGetter => CalendarGetter::DaysInYear,
        PlainDateNative::TemporalPlainDateMonthsInYearGetter => CalendarGetter::MonthsInYear,
        PlainDateNative::TemporalPlainDateInLeapYearGetter => CalendarGetter::InLeapYear,
        _ => unreachable!("the route families before this one route their natives"),
    }
}
