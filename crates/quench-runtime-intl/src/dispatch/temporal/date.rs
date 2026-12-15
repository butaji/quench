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
                let constructor = self.temporal_plain_date_constructor(p)?;
                self.temporal_plain_date_from(p, constructor, args)
            }
            PlainDateNative::TemporalPlainDateCompare => self.temporal_plain_date_compare(p, args),
            _ => self.temporal_plain_date_route_getters(p, call, this, args),
        }
    }

    fn temporal_plain_date_route_getters(
        &mut self,
        p: &ResidualProgram,
        call: PlainDateNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match call {
            PlainDateNative::TemporalPlainDateCalendarIdGetter => {
                self.temporal_plain_date_calendar_id_getter(p, this)
            }
            PlainDateNative::TemporalPlainDateYearGetter => {
                self.temporal_plain_date_year_getter(p, this)
            }
            PlainDateNative::TemporalPlainDateMonthGetter => {
                self.temporal_plain_date_month_getter(p, this)
            }
            PlainDateNative::TemporalPlainDateMonthCodeGetter => {
                self.temporal_plain_date_month_code_getter(p, this)
            }
            PlainDateNative::TemporalPlainDateDayGetter => {
                self.temporal_plain_date_day_getter(p, this)
            }
            PlainDateNative::TemporalPlainDateEraGetter => {
                self.temporal_plain_date_era_getter(p, this)
            }
            PlainDateNative::TemporalPlainDateEraYearGetter => {
                self.temporal_plain_date_era_year_getter(p, this)
            }
            PlainDateNative::TemporalPlainDateDayOfWeekGetter => {
                self.temporal_plain_date_day_of_week_getter(p, this)
            }
            _ => self.temporal_plain_date_route_getters_2(p, call, this, args),
        }
    }

    fn temporal_plain_date_route_getters_2(
        &mut self,
        p: &ResidualProgram,
        call: PlainDateNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match call {
            PlainDateNative::TemporalPlainDateDayOfYearGetter => {
                self.temporal_plain_date_day_of_year_getter(p, this)
            }
            PlainDateNative::TemporalPlainDateWeekOfYearGetter => {
                self.temporal_plain_date_week_of_year_getter(p, this)
            }
            PlainDateNative::TemporalPlainDateYearOfWeekGetter => {
                self.temporal_plain_date_year_of_week_getter(p, this)
            }
            PlainDateNative::TemporalPlainDateDaysInWeekGetter => {
                self.temporal_plain_date_days_in_week_getter(p, this)
            }
            PlainDateNative::TemporalPlainDateDaysInMonthGetter => {
                self.temporal_plain_date_days_in_month_getter(p, this)
            }
            PlainDateNative::TemporalPlainDateDaysInYearGetter => {
                self.temporal_plain_date_days_in_year_getter(p, this)
            }
            PlainDateNative::TemporalPlainDateMonthsInYearGetter => {
                self.temporal_plain_date_months_in_year_getter(p, this)
            }
            PlainDateNative::TemporalPlainDateInLeapYearGetter => {
                self.temporal_plain_date_in_leap_year_getter(p, this)
            }
            _ => unreachable!("the route families before this one route their natives"),
        }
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
