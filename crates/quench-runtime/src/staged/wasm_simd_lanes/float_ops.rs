//! Float lane operators: each float operator applied lane by lane, the comparisons, the pseudo
//! minimum and maximum, and the unary operators.

use super::*;
use crate::staged::wasm_float::float_binary;

/// The bit width of a float type's lanes.
#[cfg_attr(not(quench_unoptimized), inline(always))]
const fn float_width(float: Float) -> u32 {
    match float {
        Float::F32 => F32_BITS,
        Float::F64 => F64_BITS,
    }
}

/// Each lane's float operator (`float_binary`: the canonical NaN for an extremum with a NaN operand).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn float_lanes(left: u128, right: u128, float: Float, operator: FloatBinary) -> u128 {
    zip(
        left,
        right,
        float_width(float),
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |x, y| float_binary(&mut ConcreteWasm, operator, float, x, y),
    )
}

/// Each lane's comparison, all ones where it holds.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn float_compare(left: u128, right: u128, float: Float, operator: FloatBinary) -> u128 {
    let width = float_width(float);
    zip(
        left,
        right,
        width,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |x, y| {
            when(
                float_binary(&mut ConcreteWasm, operator, float, x, y) != 0,
                width,
            )
        },
    )
}

/// Each lane's pseudo-min or -max: the right lane where `comparison` holds, else the left; the bits
/// are the operands', not the comparison's.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn float_pseudo(left: u128, right: u128, float: Float, comparison: FloatBinary) -> u128 {
    zip(
        left,
        right,
        float_width(float),
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |x, y| {
            if float_binary(&mut ConcreteWasm, comparison, float, x, y) != 0 {
                y
            } else {
                x
            }
        },
    )
}

/// Each lane's unary float operator.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn float_unary(bits: u128, float: Float, operator: FloatUnary) -> u128 {
    each(
        bits,
        float_width(float),
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |x| ConcreteWasm.operate_float_unary(operator, float, x),
    )
}
