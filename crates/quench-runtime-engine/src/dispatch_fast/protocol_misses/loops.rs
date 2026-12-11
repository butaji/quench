//! Protocol misses of loop headers and numeric protocol records (`protocol_family::LOOP`).

use super::super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;

/// `f64_sqrt_miss::<ACC_NONE>`.
pub(crate) const F64_SQRT_NONE: u8 = 0;
/// `f64_sqrt_miss::<ACC_A>`.
pub(crate) const F64_SQRT_A: u8 = 1;
/// `f64_sqrt_miss::<ACC_B>`.
pub(crate) const F64_SQRT_B: u8 = 2;
/// `f64_sqrt_miss::<ACC_C>`.
pub(crate) const F64_SQRT_C: u8 = 3;
/// `f64_sqrt_miss::<ACC_PAIR>`.
pub(crate) const F64_SQRT_PAIR: u8 = 4;

/// The miss body of a record of this family with static parameters `parameters`
/// (`protocol_row!(OP, ACC, { protocol_family::LOOP | parameters })`).
pub(crate) const fn loop_miss_of(parameters: u8) -> LaneRow {
    match parameters {
        F64_SQRT_NONE => lane_row!(f64_sqrt_miss::<ACC_NONE>; ACC_NONE),
        F64_SQRT_A => lane_row!(f64_sqrt_miss::<ACC_A>; ACC_A),
        F64_SQRT_B => lane_row!(f64_sqrt_miss::<ACC_B>; ACC_B),
        F64_SQRT_C => lane_row!(f64_sqrt_miss::<ACC_C>; ACC_C),
        F64_SQRT_PAIR => lane_row!(f64_sqrt_miss::<ACC_PAIR>; ACC_PAIR),
        _ => lane_row!(general_step_in_lane),
    }
}
