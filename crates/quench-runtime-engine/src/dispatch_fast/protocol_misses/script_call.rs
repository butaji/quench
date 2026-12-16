//! Protocol misses of script calls (`protocol_family::SCRIPT_CALL`).

use super::super::*;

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
const _: () = assert!(CROSS_PLAIN_4 == CROSS_PLAIN_0 + 4);
/// The frame call row (`CallForm::frame`) and its miss, `script_call_frame_miss`.
pub(crate) const FRAME: u8 = 25;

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

/// The argument count and `PLAIN` bit of a plain script call's argument codes `parameters` (`RETURNS`
/// ignored): the count `ARGC_ANY` names is `ANY_ARGC`. `None` for the forms that name no count.
pub(crate) const fn argc_code(parameters: u8) -> Option<(u16, bool)> {
    let code = parameters & !RETURNS;
    if code & !PLAIN > ARGC_ANY {
        return None;
    }
    let argc = code & !PLAIN;
    let argc = if argc == ARGC_ANY { ANY_ARGC } else { argc as u16 };
    Some((argc, code & PLAIN != 0))
}

/// The `script_call_prove_miss` instance of the argument count `$n` (`argc_code`), without `PLAIN`.
macro_rules! counted_argc_row {
    ($n:expr) => {
        lane_row!(script_call_prove_miss::<{ $n }, false>; $n, false)
    };
}

/// The `script_call_prove_miss` instance of the argument count `$n` (`argc_code`), `PLAIN`.
macro_rules! plain_argc_row {
    ($n:expr) => {
        lane_row!(script_call_prove_miss::<{ $n }, true>; $n, true)
    };
}

/// The miss body of the script-call forms that name their argument count, plain or not, of
/// `parameters` (its `RETURNS` cleared), or `None` for the other forms.
const fn argc_miss_of(parameters: u8) -> Option<LaneRow> {
    let Some((argc, plain)) = argc_code(parameters) else {
        return None;
    };
    Some(if plain {
        by_argc!(argc, plain_argc_row, plain_argc_row!(ANY_ARGC))
    } else {
        by_argc!(argc, counted_argc_row, counted_argc_row!(ANY_ARGC))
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
        _ => return None,
    })
}
