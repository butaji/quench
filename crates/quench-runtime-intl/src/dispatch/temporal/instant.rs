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
            InstantNative::Instant
            | InstantNative::InstantFrom
            | InstantNative::InstantCompare
            | InstantNative::InstantFromEpochMilliseconds
            | InstantNative::InstantFromEpochNanoseconds
            | InstantNative::InstantEpochNanosecondsGetter
            | InstantNative::InstantEpochMillisecondsGetter
            | InstantNative::InstantToString
            | InstantNative::InstantToJSON
            | InstantNative::InstantValueOf
            | InstantNative::InstantEquals
            | InstantNative::InstantAdd
            | InstantNative::InstantSubtract
            | InstantNative::InstantRound
            | InstantNative::InstantSince
            | InstantNative::InstantUntil
            | InstantNative::InstantToZonedDateTimeISO => {
                self.temporal_instant_native(p, call, this, args)
            }
        }
    }
}
