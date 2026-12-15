//! Temporal routes of the time family: each family's natives, matched by member.

use super::*;

/// The `PLAIN_TIME_FIELDS` index of each PlainTime getter from the second on (the hour and minute are 0 and 1).
const PLAIN_TIME_SECOND_FIELD: usize = 2;
const PLAIN_TIME_MILLISECOND_FIELD: usize = 3;
const PLAIN_TIME_MICROSECOND_FIELD: usize = 4;
const PLAIN_TIME_NANOSECOND_FIELD: usize = 5;

#[quench_macros::ext(TemporalTimeRoutes)]
impl Vm {
    fn temporal_duration_route(
        &mut self,
        p: &ResidualProgram,
        call: DurationNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match call {
            DurationNative::TemporalDuration
            | DurationNative::TemporalDurationFrom
            | DurationNative::TemporalDurationCompare
            | DurationNative::TemporalDurationAdd
            | DurationNative::TemporalDurationSubtract
            | DurationNative::TemporalDurationWith
            | DurationNative::TemporalDurationAbs
            | DurationNative::TemporalDurationNegated
            | DurationNative::TemporalDurationTotal
            | DurationNative::TemporalDurationRound
            | DurationNative::TemporalDurationToString
            | DurationNative::TemporalDurationToJSON
            | DurationNative::TemporalDurationValueOf
            | DurationNative::TemporalDurationYearsGetter
            | DurationNative::TemporalDurationMonthsGetter
            | DurationNative::TemporalDurationWeeksGetter
            | DurationNative::TemporalDurationDaysGetter
            | DurationNative::TemporalDurationHoursGetter
            | DurationNative::TemporalDurationMinutesGetter
            | DurationNative::TemporalDurationSecondsGetter
            | DurationNative::TemporalDurationMillisecondsGetter
            | DurationNative::TemporalDurationMicrosecondsGetter
            | DurationNative::TemporalDurationNanosecondsGetter
            | DurationNative::TemporalDurationSignGetter
            | DurationNative::TemporalDurationBlankGetter => {
                self.temporal_duration_native(p, call, this, args)
            }
        }
    }

    fn temporal_plain_time_route(
        &mut self,
        p: &ResidualProgram,
        call: PlainTimeNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match call {
            PlainTimeNative::TemporalPlainTime => {
                Err(self.type_error(p, "Temporal.PlainTime requires new".into()))
            }
            PlainTimeNative::TemporalPlainTimeFrom => self.temporal_plain_time_from(p, args),
            PlainTimeNative::TemporalPlainTimeCompare => self.temporal_plain_time_compare(p, args),
            PlainTimeNative::TemporalPlainTimeAdd => {
                self.temporal_plain_time_brand(p, this)?;
                self.temporal_plain_time_add(p, Arithmetic::Add, this, args)
            }
            PlainTimeNative::TemporalPlainTimeSubtract => {
                self.temporal_plain_time_brand(p, this)?;
                self.temporal_plain_time_add(p, Arithmetic::Subtract, this, args)
            }
            PlainTimeNative::TemporalPlainTimeEquals => {
                self.temporal_plain_time_brand(p, this)?;
                self.temporal_plain_time_equals(p, this, args)
            }
            PlainTimeNative::TemporalPlainTimeValueOf => {
                Err(self.type_error(p, "Cannot convert PlainTime to a number".into()))
            }
            PlainTimeNative::TemporalPlainTimeRound => {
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
            PlainTimeNative::TemporalPlainTimeUntil => {
                self.temporal_plain_time_brand(p, this)?;
                self.temporal_plain_time_difference(p, DifferenceDirection::Until, this, args)
            }
            PlainTimeNative::TemporalPlainTimeSince => {
                self.temporal_plain_time_brand(p, this)?;
                self.temporal_plain_time_difference(p, DifferenceDirection::Since, this, args)
            }
            PlainTimeNative::TemporalPlainTimeToString => {
                self.temporal_plain_time_brand(p, this)?;
                self.temporal_plain_time_to_string(p, this, args.first().copied().unwrap_or(Value::UNDEFINED))
            }
            PlainTimeNative::TemporalPlainTimeToJSON => {
                self.temporal_plain_time_brand(p, this)?;
                self.temporal_plain_time_to_string(p, this, Value::UNDEFINED)
            }
            PlainTimeNative::TemporalPlainTimeWith => {
                self.temporal_plain_time_brand(p, this)?;
                self.temporal_plain_time_with(p, this, args)
            }
            _ => self.temporal_plain_time_route_getters(p, call, this, args),
        }
    }

    fn temporal_plain_time_route_getters(
        &mut self,
        p: &ResidualProgram,
        call: PlainTimeNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match call {
            // The fields in `PLAIN_TIME_FIELDS` order: hour, minute, second, millisecond,
            // microsecond, nanosecond.
            PlainTimeNative::TemporalPlainTimeHourGetter => {
                self.temporal_plain_time_getter(p, this, 0)
            }
            PlainTimeNative::TemporalPlainTimeMinuteGetter => {
                self.temporal_plain_time_getter(p, this, 1)
            }
            PlainTimeNative::TemporalPlainTimeSecondGetter => {
                self.temporal_plain_time_getter(p, this, PLAIN_TIME_SECOND_FIELD)
            }
            PlainTimeNative::TemporalPlainTimeMillisecondGetter => {
                self.temporal_plain_time_getter(p, this, PLAIN_TIME_MILLISECOND_FIELD)
            }
            PlainTimeNative::TemporalPlainTimeMicrosecondGetter => {
                self.temporal_plain_time_getter(p, this, PLAIN_TIME_MICROSECOND_FIELD)
            }
            PlainTimeNative::TemporalPlainTimeNanosecondGetter => {
                self.temporal_plain_time_getter(p, this, PLAIN_TIME_NANOSECOND_FIELD)
            }
            _ => unreachable!("the route families before this one route their natives"),
        }
    }
}
