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
            PlainDateNative::Date => {
                Err(self.type_error(p, "Temporal.PlainDate requires new".into()))
            }
            PlainDateNative::DateFrom => {
                let constructor = self.temporal_intrinsic(p, "PlainDate")?;
                self.temporal_plain_date_from(p, constructor, args)
            }
            PlainDateNative::DateCompare => self.temporal_plain_date_compare(p, args),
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
            PlainDateNative::DateCalendarIdGetter => CalendarGetter::CalendarId,
            PlainDateNative::DateYearGetter => CalendarGetter::Year,
            PlainDateNative::DateMonthGetter => CalendarGetter::Month,
            PlainDateNative::DateMonthCodeGetter => CalendarGetter::MonthCode,
            PlainDateNative::DateDayGetter => CalendarGetter::Day,
            PlainDateNative::DateEraGetter => CalendarGetter::Era,
            PlainDateNative::DateEraYearGetter => CalendarGetter::EraYear,
            PlainDateNative::DateDayOfWeekGetter => CalendarGetter::DayOfWeek,
            PlainDateNative::DateDayOfYearGetter => CalendarGetter::DayOfYear,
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
            PlainDateConversionNative::ToString => {
                self.temporal_plain_date_to_string_method(p, this, args)
            }
            PlainDateConversionNative::ToJSON => {
                self.temporal_plain_date_to_json(p, this)
            }
            PlainDateConversionNative::ToLocaleString => {
                self.temporal_to_locale_string(p, this, args)
            }
            PlainDateConversionNative::ToPlainDateTime => {
                crate::temporal_plain_date_time_conversion::convert(self, p, this, args)
            }
            PlainDateConversionNative::ToPlainMonthDay => {
                crate::temporal_date_projection::to_plain_month_day(self, p, this)
            }
            PlainDateConversionNative::ToPlainYearMonth => {
                crate::temporal_date_projection::to_plain_year_month(self, p, this)
            }
            PlainDateConversionNative::ToZonedDateTime => {
                crate::temporal_date_projection::to_zoned_date_time(self, p, this, args)
            }
            PlainDateConversionNative::Equals => {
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
            PlainDateConversionNative::With => {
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
            PlainDateMoreNative::WithCalendar => {
                self.temporal_plain_date_with_calendar(p, this, args)
            }
            PlainDateMoreNative::ValueOf => Err(self.type_error(
                p,
                "Temporal.PlainDate.prototype.valueOf is not allowed".into(),
            )),
            PlainDateMoreNative::Add => {
                self.temporal_plain_date_arithmetic(p, Arithmetic::Add, this, args)
            }
            PlainDateMoreNative::Subtract => {
                self.temporal_plain_date_arithmetic(p, Arithmetic::Subtract, this, args)
            }
            PlainDateMoreNative::Until => {
                self.temporal_plain_date_difference(p, DifferenceDirection::Until, this, args)
            }
            PlainDateMoreNative::Since => {
                self.temporal_plain_date_difference(p, DifferenceDirection::Since, this, args)
            }
        }
    }
}

/// The calendar getter of a week or month-span field, routed from the field getters.
fn temporal_plain_date_week_getter(call: PlainDateNative) -> CalendarGetter {
    match call {
        PlainDateNative::DateWeekOfYearGetter => CalendarGetter::WeekOfYear,
        PlainDateNative::DateYearOfWeekGetter => CalendarGetter::YearOfWeek,
        PlainDateNative::DateDaysInWeekGetter => CalendarGetter::DaysInWeek,
        PlainDateNative::DateDaysInMonthGetter => CalendarGetter::DaysInMonth,
        PlainDateNative::DateDaysInYearGetter => CalendarGetter::DaysInYear,
        PlainDateNative::DateMonthsInYearGetter => CalendarGetter::MonthsInYear,
        PlainDateNative::DateInLeapYearGetter => CalendarGetter::InLeapYear,
        _ => unreachable!("the route families before this one route their natives"),
    }
}
