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
            PlainDateTimeNative::Time => {
                Err(self.type_error(p, "Temporal.PlainDateTime requires new".into()))
            }
            PlainDateTimeNative::TimeFrom => {
                let constructor = self.temporal_intrinsic(p, "PlainDateTime")?;
                self.temporal_plain_date_time_from(p, constructor, args)
            }
            PlainDateTimeNative::TimeCompare => {
                self.temporal_plain_date_time_compare(p, args)
            }
            PlainDateTimeNative::TimeAdd => {
                self.temporal_plain_date_time_arithmetic(p, Arithmetic::Add, this, args)
            }
            PlainDateTimeNative::TimeSubtract => {
                self.temporal_plain_date_time_arithmetic(p, Arithmetic::Subtract, this, args)
            }
            PlainDateTimeNative::TimeRound => {
                self.temporal_plain_date_time_round(p, this, args)
            }
            PlainDateTimeNative::TimeUntil => {
                self.temporal_plain_date_time_difference(p, DifferenceDirection::Until, this, args)
            }
            PlainDateTimeNative::TimeSince => {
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
            PlainDateTimeNative::TimeToString => {
                self.temporal_plain_date_time_to_text(p, this, args.first().copied().unwrap_or(Value::UNDEFINED))
            }
            PlainDateTimeNative::TimeToJSON => {
                self.temporal_plain_date_time_to_text(p, this, Value::UNDEFINED)
            }
            PlainDateTimeNative::TimeToPlainDate => {
                self.temporal_plain_date_time_to_plain_date(p, this)
            }
            PlainDateTimeNative::TimeToPlainTime => {
                self.temporal_plain_date_time_to_plain_time(p, this)
            }
            PlainDateTimeNative::TimeValueOf => {
                Err(self.type_error(p, "Cannot convert PlainDateTime to a number".into()))
            }
            PlainDateTimeNative::TimeToZonedDateTime => {
                self.temporal_plain_date_time_to_zoned_date_time(p, this, args)
            }
            PlainDateTimeNative::TimeWith => {
                self.temporal_plain_date_time_with(p, this, args)
            }
            PlainDateTimeNative::TimeWithCalendar => {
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
            PlainDateTimeNative::TimeWithPlainTime => {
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
        self.calendar_route(p, PLAIN_DATE_TIME_FIELD_ROWS, call, this, Self::temporal_plain_date_time_view)
    }

    fn temporal_plain_date_time_more_route(
        &mut self,
        p: &ResidualProgram,
        call: PlainDateTimeMoreNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match call {
            PlainDateTimeMoreNative::Equals => {
                self.temporal_plain_date_time_equals(p, this, args)
            }
            _ => match getter_row(PLAIN_DATE_TIME_CLOCK_ROWS, call) {
                Some(field) => self.temporal_plain_date_time_clock_getter(p, this, field),
                None => self.calendar_route(
                    p,
                    PLAIN_DATE_TIME_MORE_CALENDAR_ROWS,
                    call,
                    this,
                    Self::temporal_plain_date_time_view,
                ),
            },
        }
    }
}
