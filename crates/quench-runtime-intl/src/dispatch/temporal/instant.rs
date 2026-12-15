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
}
