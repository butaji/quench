//! Protocol misses of forwarded and kept calls, tier prologues and body entries (`protocol_family::ENTRY`).

use super::super::*;

miss_table! { fn entry_miss_of {
    /// A call of a target that keeps its activation (`script_call_keeping_miss`).
    SCRIPT_CALL_KEEPING = 0 => lane_row!(super::super::script_call_keeping_miss),
    /// A forwarding call (`forward_call_miss`).
    FORWARD_CALL = 1 => lane_row!(super::super::forward_call_miss),
    /// A Math call of Numbers (`call_math_miss`).
    CALL_MATH = 0x82 => lane_row!(super::super::call_math_miss),
    /// An array callback call (`call_array_callback_miss`).
    CALL_ARRAY_CALLBACK = 0x81 => lane_row!(super::super::call_array_callback_miss),
    /// A frameless activation's tier prologue (the tier prologue row (`PrologueFrame::tier_prologue`), the `TierPrologue` record).
    TIER_PROLOGUE = 2 => lane_row!(general_step_in_lane),
    /// A specialized body's prologue (the body entry row (`PrologueFrame::body_entry`), the `BodyEntry` record).
    BODY_ENTRY = 3 => lane_row!(general_step_in_lane),
} }
