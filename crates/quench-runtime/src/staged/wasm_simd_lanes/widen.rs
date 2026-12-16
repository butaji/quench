//! Lane-count-changing operators: narrowing and widening lanes, extended multiplies, pairwise
//! sums and dot products.

use super::*;

/// `left`'s then `right`'s lanes, each signed source lane saturated to `width` bits.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn narrow(left: u128, right: u128, width: u32, sign: bool) -> u128 {
    let source = width * LANE_RATIO;
    let count = lanes_of(source);
    let mut result = 0;
    let mut index = 0;
    while index < lanes_of(width) {
        let bits = if index < count { left } else { right };
        let value = signed(lane(bits, source, (index & (count - 1)) as u8), source);
        result = replace(result, width, index as u8, saturate(value, width, sign));
        index += 1;
    }
    result
}

/// The lanes of `bits`' low (or high) half, each widened to `width` bits.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn extend(bits: u128, width: u32, sign: bool, high: bool) -> u128 {
    let source = width / LANE_RATIO;
    let first = if high { lanes_of(width) } else { 0 };
    let mut result = 0;
    let mut index = 0;
    while index < lanes_of(width) {
        let value = lane_as(lane(bits, source, (first + index) as u8), source, sign);
        result = replace(result, width, index as u8, value as u64);
        index += 1;
    }
    result
}

/// Each wide lane is the product of one half's narrow lanes of `left` and `right`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn extend_multiply(left: u128, right: u128, width: u32, sign: bool, high: bool) -> u128 {
    let source = width / LANE_RATIO;
    let first = if high { lanes_of(width) } else { 0 };
    let mut result = 0;
    let mut index = 0;
    while index < lanes_of(width) {
        let at = (first + index) as u8;
        let a = lane_as(lane(left, source, at), source, sign) as u64;
        let b = lane_as(lane(right, source, at), source, sign) as u64;
        result = replace(result, width, index as u8, a.wrapping_mul(b));
        index += 1;
    }
    result
}

/// Each lane is the sum of an adjacent narrow pair of `bits`, widened.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn pairwise_add(bits: u128, width: u32, sign: bool) -> u128 {
    let source = width / LANE_RATIO;
    let mut result = 0;
    let mut index = 0;
    while index < lanes_of(width) {
        let low = (LANE_RATIO * index) as u8;
        let a = lane_as(lane(bits, source, low), source, sign);
        let b = lane_as(lane(bits, source, low + 1), source, sign);
        result = replace(result, width, index as u8, a.wrapping_add(b) as u64);
        index += 1;
    }
    result
}

/// Each i32 lane is the wrapping sum of two i16 products (`i32x4.dot_i16x8_s`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn dot(left: u128, right: u128) -> u128 {
    let product = |at: u8| {
        crate::staged::int_math::int_multiply(
            signed(lane(left, I16_BITS, at), I16_BITS) as i32,
            signed(lane(right, I16_BITS, at), I16_BITS) as i32,
        )
    };
    let mut result = 0;
    let mut index = 0;
    while index < I32_LANES {
        let low = (LANE_RATIO * index) as u8;
        let sum = product(low).wrapping_add(product(low + 1));
        result = replace(result, I32_BITS, index as u8, sum as u32 as u64);
        index += 1;
    }
    result
}

/// Each i16 lane is the saturated sum of two signed i8 products (`i16x8.relaxed_dot_i8x16_i7x16_s`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn relaxed_dot(left: u128, right: u128) -> u128 {
    let mut result = 0;
    let mut index = 0;
    while index < I16_LANES {
        let mut sum: i64 = 0;
        let mut part = 0;
        while part < LANE_RATIO {
            let at = (LANE_RATIO * index + part) as u8;
            sum += signed(lane(left, u8::BITS, at), u8::BITS)
                * signed(lane(right, u8::BITS, at), u8::BITS);
            part += 1;
        }
        result = replace(result, I16_BITS, index as u8, saturate(sum, I16_BITS, true));
        index += 1;
    }
    result
}
