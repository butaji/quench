//! Protocol misses of script calls (`protocol_family::SCRIPT_CALL`).

use super::super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;

// Parameter codes (the low byte of `protocol_family::SCRIPT_CALL | code`). The argument count of
// `script_call_prove_miss` is in bits 0-2 (`ANY_ARGC` is 5), `PLAIN` is bit 3, and `RETURNS` (a returning
// call whose completion the row admits statically, `specialize_script_calls`) is bit 5.

/// `script_call_prove_miss::<0, false>`.
pub(crate) const ARGC_0: u8 = 0;
/// `script_call_prove_miss::<1, false>`.
pub(crate) const ARGC_1: u8 = 1;
/// `script_call_prove_miss::<2, false>`.
pub(crate) const ARGC_2: u8 = 2;
/// `script_call_prove_miss::<3, false>`.
pub(crate) const ARGC_3: u8 = 3;
/// `script_call_prove_miss::<4, false>`.
pub(crate) const ARGC_4: u8 = 4;
/// `script_call_prove_miss::<ANY_ARGC, false>`.
pub(crate) const ARGC_ANY: u8 = 5;
/// The `PLAIN` bit of `script_call_prove_miss`.
pub(crate) const PLAIN: u8 = 8;
/// `script_call_prove_miss::<0, true>`.
pub(crate) const PLAIN_ARGC_0: u8 = PLAIN | ARGC_0;
/// `script_call_prove_miss::<1, true>`.
pub(crate) const PLAIN_ARGC_1: u8 = PLAIN | ARGC_1;
/// `script_call_prove_miss::<2, true>`.
pub(crate) const PLAIN_ARGC_2: u8 = PLAIN | ARGC_2;
/// `script_call_prove_miss::<3, true>`.
pub(crate) const PLAIN_ARGC_3: u8 = PLAIN | ARGC_3;
/// `script_call_prove_miss::<4, true>`.
pub(crate) const PLAIN_ARGC_4: u8 = PLAIN | ARGC_4;
/// `script_call_prove_miss::<ANY_ARGC, true>`.
pub(crate) const PLAIN_ARGC_ANY: u8 = PLAIN | ARGC_ANY;
/// The `RETURNS` bit of `script_call_prove_miss`: the call returns its callee's completion, which the
/// row admits (`concrete_admits_returning_call`). Its miss is the same as without it.
pub(crate) const RETURNS: u8 = 32;
/// `script_call_full_miss`.
pub(crate) const FULL: u8 = 16;
/// `script_call_environment_miss`.
pub(crate) const ENVIRONMENT: u8 = 17;
/// `script_call_settles_miss`.
pub(crate) const SETTLES: u8 = 18;
/// `script_call_cross_miss`.
pub(crate) const CROSS: u8 = 19;
/// `script_call_cross_plain_miss::<0>`.
pub(crate) const CROSS_PLAIN_0: u8 = 20;
/// `script_call_cross_plain_miss::<1>`.
pub(crate) const CROSS_PLAIN_1: u8 = 21;
/// `script_call_cross_plain_miss::<2>`.
pub(crate) const CROSS_PLAIN_2: u8 = 22;
/// `script_call_cross_plain_miss::<3>`.
pub(crate) const CROSS_PLAIN_3: u8 = 23;
/// `script_call_cross_plain_miss::<4>`.
pub(crate) const CROSS_PLAIN_4: u8 = 24;
/// The frame call row (`CallForm::frame`) and its miss, `script_call_frame_miss`.
pub(crate) const FRAME: u8 = 25;
/// `script_call_cross_leaf_miss::<0>`.
pub(crate) const CROSS_LEAF_0: u8 = 26;
/// `script_call_cross_leaf_miss::<1>`.
pub(crate) const CROSS_LEAF_1: u8 = 27;
/// `script_call_cross_leaf_miss::<2>`.
pub(crate) const CROSS_LEAF_2: u8 = 28;
/// `script_call_cross_leaf_miss::<3>`.
pub(crate) const CROSS_LEAF_3: u8 = 29;
/// `script_call_cross_leaf_miss::<4>`.
pub(crate) const CROSS_LEAF_4: u8 = 30;

/// The miss body of a record of this family with static parameters `parameters`
/// (`protocol_row!(OP, ACC, { protocol_family::SCRIPT_CALL | parameters })`).
pub(crate) const fn script_call_miss_of(parameters: u8) -> LaneRow {
    let parameters = parameters & !RETURNS;
    match argc_miss_of(parameters) {
        Some(handler) => handler,
        None => match family_miss_of(parameters) {
            Some(handler) => handler,
            None => lane_row!(general_step_in_lane),
        },
    }
}

/// The miss body of the script-call forms that name their argument count, plain or not, of
/// `parameters` (its `RETURNS` cleared), or `None` for the other forms.
const fn argc_miss_of(parameters: u8) -> Option<LaneRow> {
    match counted_argc_miss_of(parameters) {
        Some(handler) => Some(handler),
        None => plain_argc_miss_of(parameters),
    }
}

/// The miss body of the script-call forms that name their argument count without `PLAIN`
/// (`parameters`' `RETURNS` cleared), or `None` for the other forms.
const fn counted_argc_miss_of(parameters: u8) -> Option<LaneRow> {
    Some(match parameters {
        ARGC_0 => lane_row!(script_call_prove_miss::<0, false>; 0, false),
        ARGC_1 => lane_row!(script_call_prove_miss::<1, false>; 1, false),
        ARGC_2 => lane_row!(script_call_prove_miss::<{ ARGC_2 as u16 }, false>; ARGC_2 as u16, false),
        ARGC_3 => lane_row!(script_call_prove_miss::<{ ARGC_3 as u16 }, false>; ARGC_3 as u16, false),
        ARGC_4 => lane_row!(script_call_prove_miss::<{ ARGC_4 as u16 }, false>; ARGC_4 as u16, false),
        ARGC_ANY => lane_row!(script_call_prove_miss::<ANY_ARGC, false>; ANY_ARGC, false),
        _ => return None,
    })
}

/// The miss body of the `PLAIN` script-call forms that name their argument count, or `None` for the
/// other forms.
const fn plain_argc_miss_of(parameters: u8) -> Option<LaneRow> {
    Some(match parameters {
        PLAIN_ARGC_0 => lane_row!(script_call_prove_miss::<0, true>; 0, true),
        PLAIN_ARGC_1 => lane_row!(script_call_prove_miss::<1, true>; 1, true),
        PLAIN_ARGC_2 => lane_row!(script_call_prove_miss::<{ ARGC_2 as u16 }, true>; ARGC_2 as u16, true),
        PLAIN_ARGC_3 => lane_row!(script_call_prove_miss::<{ ARGC_3 as u16 }, true>; ARGC_3 as u16, true),
        PLAIN_ARGC_4 => lane_row!(script_call_prove_miss::<{ ARGC_4 as u16 }, true>; ARGC_4 as u16, true),
        PLAIN_ARGC_ANY => lane_row!(script_call_prove_miss::<ANY_ARGC, true>; ANY_ARGC, true),
        _ => return None,
    })
}

/// The miss body of the script-call forms of `parameters` (its `RETURNS` cleared) that are not
/// counted by their arguments: the full, environment, settling and frame forms, then the cross-program ones.
const fn family_miss_of(parameters: u8) -> Option<LaneRow> {
    Some(match parameters {
        FULL => lane_row!(script_call_full_miss),
        ENVIRONMENT => lane_row!(script_call_environment_miss),
        SETTLES => lane_row!(script_call_settles_miss),
        FRAME => lane_row!(script_call_frame_miss),
        _ => return cross_miss_of(parameters),
    })
}

/// The miss body of the cross-program script-call forms of `parameters`, or `None` for the other forms.
const fn cross_miss_of(parameters: u8) -> Option<LaneRow> {
    Some(match parameters {
        CROSS => lane_row!(script_call_cross_miss),
        CROSS_PLAIN_0 => lane_row!(script_call_cross_plain_miss::<0>; 0),
        CROSS_PLAIN_1 => lane_row!(script_call_cross_plain_miss::<1>; 1),
        CROSS_PLAIN_2 => lane_row!(script_call_cross_plain_miss::<{ ARGC_2 as u16 }>; ARGC_2 as u16),
        CROSS_PLAIN_3 => lane_row!(script_call_cross_plain_miss::<{ ARGC_3 as u16 }>; ARGC_3 as u16),
        CROSS_PLAIN_4 => lane_row!(script_call_cross_plain_miss::<{ ARGC_4 as u16 }>; ARGC_4 as u16),
        _ => return cross_leaf_miss_of(parameters),
    })
}

const fn cross_leaf_miss_of(parameters: u8) -> Option<LaneRow> {
    Some(match parameters {
        CROSS_LEAF_0 => lane_row!(script_call_cross_leaf_miss::<0>; 0),
        CROSS_LEAF_1 => lane_row!(script_call_cross_leaf_miss::<1>; 1),
        CROSS_LEAF_2 => lane_row!(script_call_cross_leaf_miss::<{ ARGC_2 as u16 }>; ARGC_2 as u16),
        CROSS_LEAF_3 => lane_row!(script_call_cross_leaf_miss::<{ ARGC_3 as u16 }>; ARGC_3 as u16),
        CROSS_LEAF_4 => lane_row!(script_call_cross_leaf_miss::<{ ARGC_4 as u16 }>; ARGC_4 as u16),
        _ => return None,
    })
}
