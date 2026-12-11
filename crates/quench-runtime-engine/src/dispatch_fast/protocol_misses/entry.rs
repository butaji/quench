//! Protocol misses of forwarded and kept calls, tier prologues and body entries (`protocol_family::ENTRY`).

use super::super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;

/// Parameter codes of the call records (the plain and the forwarding call family).
/// A call of a target that keeps its activation (`script_call_keeping_miss`).
pub(crate) const SCRIPT_CALL_KEEPING: u8 = 0;
/// A forwarding call (`forward_call_miss`).
pub(crate) const FORWARD_CALL: u8 = 1;
/// A Math call of Numbers (`call_math_miss`).
pub(crate) const CALL_MATH: u8 = 0x82;
/// An array callback call (`call_array_callback_miss`).
pub(crate) const CALL_ARRAY_CALLBACK: u8 = 0x81;
/// A frameless activation's tier prologue (the tier prologue row (`PrologueFrame::tier_prologue`), the `TierPrologue` record).
pub(crate) const TIER_PROLOGUE: u8 = 2;
/// A specialized body's prologue (the body entry row (`PrologueFrame::body_entry`), the `BodyEntry` record).
pub(crate) const BODY_ENTRY: u8 = 3;

/// The miss body of a record of this family with static parameters `parameters`
/// (`protocol_row!(OP, ACC, { protocol_family::ENTRY | parameters })`).
pub(crate) const fn entry_miss_of(parameters: u8) -> LaneRow {
    match parameters {
        SCRIPT_CALL_KEEPING => lane_row!(super::super::script_call_keeping_miss),
        FORWARD_CALL => lane_row!(super::super::forward_call_miss),
        CALL_MATH => lane_row!(super::super::call_math_miss),
        CALL_ARRAY_CALLBACK => lane_row!(super::super::call_array_callback_miss),
        _ => lane_row!(general_step_in_lane),
    }
}
