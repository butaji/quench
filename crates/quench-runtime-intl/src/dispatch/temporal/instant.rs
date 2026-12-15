//! Temporal routes of the instant family: each family's natives, matched by member.

use super::*;

#[quench_macros::ext(TemporalInstantRoutes)]
impl Vm {
    fn temporal_instant_route(
        &mut self,
        p: &ResidualProgram,
        call: InstantNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match call {
            InstantNative::TemporalInstant
            | InstantNative::TemporalInstantFrom
            | InstantNative::TemporalInstantCompare
            | InstantNative::TemporalInstantFromEpochMilliseconds
            | InstantNative::TemporalInstantFromEpochNanoseconds
            | InstantNative::TemporalInstantEpochNanosecondsGetter
            | InstantNative::TemporalInstantEpochMillisecondsGetter
            | InstantNative::TemporalInstantToString
            | InstantNative::TemporalInstantToJSON
            | InstantNative::TemporalInstantValueOf
            | InstantNative::TemporalInstantEquals
            | InstantNative::TemporalInstantAdd
            | InstantNative::TemporalInstantSubtract
            | InstantNative::TemporalInstantRound
            | InstantNative::TemporalInstantSince
            | InstantNative::TemporalInstantUntil
            | InstantNative::TemporalInstantToZonedDateTimeISO => {
                self.temporal_instant_native(p, call, this, args)
            }
        }
    }

    fn temporal_now_route(
        &mut self,
        p: &ResidualProgram,
        call: NowNative,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match call {
            NowNative::TemporalNowInstant
            | NowNative::TemporalNowPlainDateISO
            | NowNative::TemporalNowPlainDateTimeISO
            | NowNative::TemporalNowPlainTimeISO
            | NowNative::TemporalNowTimeZoneId
            | NowNative::TemporalNowZonedDateTimeISO => {
                self.temporal_now_native(p, call, args)
            }
        }
    }

    fn temporal_projection_route(
        &mut self,
        p: &ResidualProgram,
        call: ProjectionStringNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match call {
            ProjectionStringNative::TemporalPlainMonthDayToString
            | ProjectionStringNative::TemporalPlainMonthDayToJSON
            | ProjectionStringNative::TemporalPlainMonthDayToLocaleString
            | ProjectionStringNative::TemporalPlainYearMonthToString
            | ProjectionStringNative::TemporalPlainYearMonthToJSON
            | ProjectionStringNative::TemporalPlainYearMonthToLocaleString => {
                crate::temporal_date_projection::native(self, p, call, this, args)
            }
        }
    }
}
