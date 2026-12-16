//! Protocol misses of loop headers and numeric protocol records (`protocol_family::LOOP`).

use super::super::*;

miss_table! { fn loop_miss_of {
    /// `f64_sqrt_miss::<ACC_NONE>`.
    F64_SQRT_NONE = 0 => lane_row!(f64_sqrt_miss::<ACC_NONE>; ACC_NONE),
    /// `f64_sqrt_miss::<ACC_A>`.
    F64_SQRT_A = 1 => lane_row!(f64_sqrt_miss::<ACC_A>; ACC_A),
    /// `f64_sqrt_miss::<ACC_B>`.
    F64_SQRT_B = 2 => lane_row!(f64_sqrt_miss::<ACC_B>; ACC_B),
    /// `f64_sqrt_miss::<ACC_C>`.
    F64_SQRT_C = 3 => lane_row!(f64_sqrt_miss::<ACC_C>; ACC_C),
    /// `f64_sqrt_miss::<ACC_PAIR>`.
    F64_SQRT_PAIR = 4 => lane_row!(f64_sqrt_miss::<ACC_PAIR>; ACC_PAIR),
} }
