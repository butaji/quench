//! Temporal routes of the time family: each family's natives, matched by member.

use super::*;

#[quench_macros::ext(TemporalTimeRoutes)]
impl Vm {
    fn temporal_plain_time_route(
        &mut self,
        p: &ResidualProgram,
        call: PlainTimeNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match call {
            PlainTimeNative::Time => {
                Err(self.type_error(p, "Temporal.PlainTime requires new".into()))
            }
            PlainTimeNative::TimeFrom => self.temporal_plain_time_from(p, args),
            PlainTimeNative::TimeCompare => self.temporal_plain_time_compare(p, args),
            PlainTimeNative::TimeAdd => {
                self.temporal_plain_time_brand(p, this)?;
                self.temporal_plain_time_add(p, Arithmetic::Add, this, args)
            }
            PlainTimeNative::TimeSubtract => {
                self.temporal_plain_time_brand(p, this)?;
                self.temporal_plain_time_add(p, Arithmetic::Subtract, this, args)
            }
            PlainTimeNative::TimeEquals => {
                self.temporal_plain_time_brand(p, this)?;
                self.temporal_plain_time_equals(p, this, args)
            }
            PlainTimeNative::TimeValueOf => {
                Err(self.type_error(p, "Cannot convert PlainTime to a number".into()))
            }
            PlainTimeNative::TimeRound => {
                self.temporal_plain_time_brand(p, this)?;
                self.temporal_plain_time_round(p, this, args)
            }
            _ => self.temporal_plain_time_route_methods_2(p, call, this, args),
        }
    }

    fn temporal_plain_time_route_methods_2(
        &mut self,
        p: &ResidualProgram,
        call: PlainTimeNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match call {
            PlainTimeNative::TimeUntil => {
                self.temporal_plain_time_brand(p, this)?;
                self.temporal_plain_time_difference(p, DifferenceDirection::Until, this, args)
            }
            PlainTimeNative::TimeSince => {
                self.temporal_plain_time_brand(p, this)?;
                self.temporal_plain_time_difference(p, DifferenceDirection::Since, this, args)
            }
            PlainTimeNative::TimeToString => {
                self.temporal_plain_time_brand(p, this)?;
                self.temporal_plain_time_to_string(p, this, args.first().copied().unwrap_or(Value::UNDEFINED))
            }
            PlainTimeNative::TimeToJSON => {
                self.temporal_plain_time_brand(p, this)?;
                self.temporal_plain_time_to_string(p, this, Value::UNDEFINED)
            }
            PlainTimeNative::TimeWith => {
                self.temporal_plain_time_brand(p, this)?;
                self.temporal_plain_time_with(p, this, args)
            }
            _ => self.temporal_plain_time_route_getters(p, call, this),
        }
    }

    fn temporal_plain_time_route_getters(
        &mut self,
        p: &ResidualProgram,
        call: PlainTimeNative,
        this: Value,
    ) -> Result<Value, JsError> {
        let field = match call {
            PlainTimeNative::TimeHourGetter => ClockField::Hour,
            PlainTimeNative::TimeMinuteGetter => ClockField::Minute,
            PlainTimeNative::TimeSecondGetter => ClockField::Second,
            PlainTimeNative::TimeMillisecondGetter => ClockField::Millisecond,
            PlainTimeNative::TimeMicrosecondGetter => ClockField::Microsecond,
            PlainTimeNative::TimeNanosecondGetter => ClockField::Nanosecond,
            _ => unreachable!("the route families before this one route their natives"),
        };
        self.temporal_plain_time_getter(p, this, field)
    }
}
