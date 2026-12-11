//! Protocol misses of native, applied, spread and array calls (`protocol_family::NATIVE_CALL`).

use super::super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;

/// `native_call_miss`: a `Call` record whose callee is a native.
pub(crate) const NATIVE: u8 = 0;
/// `call_array_miss`: a `CallArray` record.
pub(crate) const CALL_ARRAY: u8 = 1;
/// `call_spread_miss`: a `CallSpread` record.
pub(crate) const CALL_SPREAD: u8 = 2;

/// The miss body of a record of this family with static parameters `parameters`
/// (`protocol_row!(OP, ACC, { protocol_family::NATIVE_CALL | parameters })`).
pub(crate) const fn native_call_miss_of(parameters: u8) -> LaneRow {
    match parameters {
        NATIVE => lane_row!(native_call_miss),
        CALL_ARRAY => lane_row!(call_array_miss),
        CALL_SPREAD => lane_row!(call_spread_miss),
        _ => lane_row!(general_step_in_lane),
    }
}
