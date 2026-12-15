//! Temporal routes of the time family: each family's natives, matched by member.

use super::*;

/// The `PLAIN_TIME_FIELDS` index of each PlainTime getter from the second on (the hour and minute are 0 and 1).
const PLAIN_TIME_SECOND_FIELD: usize = 2;
const PLAIN_TIME_MILLISECOND_FIELD: usize = 3;
const PLAIN_TIME_MICROSECOND_FIELD: usize = 4;
const PLAIN_TIME_NANOSECOND_FIELD: usize = 5;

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
        match call {
            // The fields in `PLAIN_TIME_FIELDS` order: hour, minute, second, millisecond,
            // microsecond, nanosecond.
            PlainTimeNative::TimeHourGetter => {
                self.temporal_plain_time_getter(p, this, 0)
            }
            PlainTimeNative::TimeMinuteGetter => {
                self.temporal_plain_time_getter(p, this, 1)
            }
            PlainTimeNative::TimeSecondGetter => {
                self.temporal_plain_time_getter(p, this, PLAIN_TIME_SECOND_FIELD)
            }
            PlainTimeNative::TimeMillisecondGetter => {
                self.temporal_plain_time_getter(p, this, PLAIN_TIME_MILLISECOND_FIELD)
            }
            PlainTimeNative::TimeMicrosecondGetter => {
                self.temporal_plain_time_getter(p, this, PLAIN_TIME_MICROSECOND_FIELD)
            }
            PlainTimeNative::TimeNanosecondGetter => {
                self.temporal_plain_time_getter(p, this, PLAIN_TIME_NANOSECOND_FIELD)
            }
            _ => unreachable!("the route families before this one route their natives"),
        }
    }
}
