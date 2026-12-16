//! The SIMD operators' semantics on bits, written once for both tiers: the interpreter (`wasm/simd.rs`
//! wraps it at the `WasmValue` boundary) and the b-jit's vector rows (`quench-bjit/stencils`), which
//! compile this file as a stencil. Vectors are `u128`, scalars the low bits of a `u128`, and nothing
//! here names `WasmValue`, `wasmparser`, an allocation or a table of function pointers: a row takes
//! `SimdOperator::from_tag(OP)` in a const block, so its body folds to the one operator it runs.
//!
//! The operator list (`simd_operator_list!`) is the one place an operator's tag, lane width, operand
//! and result types and body are written. The enum and its tag lookup are generated from it here, and
//! `wasm/simd.rs` generates the wasmparser mapping and the kernel table from the same list.

use crate::staged::machine::{Machine, MachineStage};
use crate::staged::wasm_concrete::ConcreteWasm;
use crate::staged::wasm_float::{Float, opaque};
use crate::wasm::conversion::ScalarConversionOperator as Conversion;
use crate::wasm::float::{F64BinaryOperator as FloatBinary, F64UnaryOperator as FloatUnary};

#[path = "wasm_simd_lanes/float_ops.rs"]
mod float_ops;
#[path = "wasm_simd_lanes/widen.rs"]
mod widen;
use float_ops::{float_compare, float_lanes, float_pseudo, float_unary};
use widen::{dot, extend, extend_multiply, narrow, pairwise_add, relaxed_dot};

/// The Q15 rounding bias: half of the fraction's unit, 2^14.
const Q15_ROUNDING: i64 = 1 << 14;
/// The Q15 fraction's bit count: a product's shift back to the i16 scale.
const Q15_SHIFT: u32 = 15;
/// Bits in a 16-bit lane.
const I16_BITS: u32 = 16;
/// Bits in a 32-bit lane.
const I32_BITS: u32 = 32;
/// Bits in a 32-bit float lane.
const F32_BITS: u32 = 32;
/// Bits in a 64-bit float lane.
const F64_BITS: u32 = 64;
/// Bits in a v128 vector.
const V128_BITS: u32 = 128;
/// Bytes in a v128 vector: the bytes a swizzle or shuffle selects.
const V128_BYTES: u32 = 16;
/// The lanes of an i16x8 vector.
const I16_LANES: u32 = 8;
/// The lanes of an i32x4 vector.
const I32_LANES: u32 = 4;
/// A wide lane is two narrow lanes: the ratio of a widening, narrowing or pairwise operator.
const LANE_RATIO: u32 = 2;
/// A shuffle's byte indices are taken modulo the two vectors' 32 bytes.
const SHUFFLE_INDEX_MASK: u8 = 31;

/// `width`-bit lane mask, as a v128 value.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) const fn lane_mask(width: u32) -> u128 {
    u128::MAX >> (u128::BITS - width)
}

/// `width`-bit lane mask, as a scalar.
#[cfg_attr(not(quench_unoptimized), inline(always))]
const fn mask64(width: u32) -> u64 {
    u64::MAX >> (u64::BITS - width)
}

/// The lanes of a `width`-bit lane in a v128 (a power of two; no division).
#[cfg_attr(not(quench_unoptimized), inline(always))]
const fn lanes_of(width: u32) -> u32 {
    V128_BITS >> width.trailing_zeros()
}

/// Lane `index` of `bits`, `width` bits wide, zero-extended.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn lane(bits: u128, width: u32, index: u8) -> u64 {
    ((bits >> (width * u32::from(index))) & lane_mask(width)) as u64
}

/// `bits` with lane `index` set to the low `width` bits of `value`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn replace(bits: u128, width: u32, index: u8, value: u64) -> u128 {
    let shift = width * u32::from(index);
    let mask = lane_mask(width);
    (bits & !(mask << shift)) | ((u128::from(value) & mask) << shift)
}

/// The `width`-bit lane `bits` holds, read as two's complement and sign-extended.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn signed(bits: u64, width: u32) -> i64 {
    let shift = u64::BITS - width;
    ((bits << shift) as i64) >> shift
}

/// The `width`-bit lane `bits` holds as an integer: signed when `sign`, else zero-extended.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn lane_as(bits: u64, width: u32, sign: bool) -> i64 {
    if sign {
        signed(bits, width)
    } else {
        bits as i64
    }
}

/// All ones in a `width`-bit lane where `holds`, zero where not. Opaque in the stencil build, where
/// the backend would otherwise gather sixteen byte masks through constant-pool shuffles.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn when(holds: bool, width: u32) -> u64 {
    opaque(if holds { mask64(width) } else { 0 })
}

/// `value` clamped to the `width`-bit lane's range (signed or unsigned), as the lane's bits.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn saturate(value: i64, width: u32, sign: bool) -> u64 {
    let (low, high) = if sign {
        let bound = 1i64 << (width - 1);
        (-bound, bound - 1)
    } else {
        (0, mask64(width) as i64)
    };
    (if value < low {
        low
    } else if value > high {
        high
    } else {
        value
    }) as u64
}

/// Each lane of `bits` through `operation`, `width` bits wide.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn each(bits: u128, width: u32, operation: impl Fn(u64) -> u64) -> u128 {
    let mut result = 0;
    let mut index = 0;
    while index < lanes_of(width) {
        let at = index as u8;
        result = replace(result, width, at, operation(lane(bits, width, at)));
        index += 1;
    }
    result
}

/// Each lane pair of `left` and `right` through `operation`, `width` bits wide.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn zip(left: u128, right: u128, width: u32, operation: impl Fn(u64, u64) -> u64) -> u128 {
    let mut result = 0;
    let mut index = 0;
    while index < lanes_of(width) {
        let at = index as u8;
        result = replace(
            result,
            width,
            at,
            operation(lane(left, width, at), lane(right, width, at)),
        );
        index += 1;
    }
    result
}

/// Each lane pair where `holds` is all ones, the rest zero.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn compare(left: u128, right: u128, width: u32, holds: impl Fn(u64, u64) -> bool) -> u128 {
    zip(
        left,
        right,
        width,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |x, y| when(holds(x, y), width),
    )
}

/// Every lane set to `value`'s low `width` bits.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn splat(value: u64, width: u32) -> u128 {
    each(
        0,
        width,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |_| value,
    )
}

/// Each lane negated (wrapping).
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn negate(bits: u128, width: u32) -> u128 {
    each(
        bits,
        width,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |x| 0u64.wrapping_sub(x),
    )
}

/// Each lane's magnitude (wrapping at the minimum).
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn absolute(bits: u128, width: u32) -> u128 {
    each(
        bits,
        width,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |x| {
            if signed(x, width) < 0 {
                0u64.wrapping_sub(x)
            } else {
                x
            }
        },
    )
}

/// 1 where every lane is nonzero.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn all_true(bits: u128, width: u32) -> u128 {
    let mut all = true;
    let mut index = 0;
    while index < lanes_of(width) {
        all = all && lane(bits, width, index as u8) != 0;
        index += 1;
    }
    u128::from(all)
}

/// Each lane's sign bit gathered into the low bits, lane 0 lowest.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn bitmask(bits: u128, width: u32) -> u128 {
    let mut result: u128 = 0;
    let mut index = 0;
    while index < lanes_of(width) {
        result |= u128::from(lane(bits, width, index as u8) >> (width - 1)) << index;
        index += 1;
    }
    result
}

/// Each byte's population count.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn population_count(bits: u128) -> u128 {
    each(
        bits,
        u8::BITS,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |x| u64::from(x.count_ones()),
    )
}

/// Each lane shifted left by `count` modulo the lane width.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn shift_left(bits: u128, count: u128, width: u32) -> u128 {
    let amount = (count as u32) & (width - 1);
    each(
        bits,
        width,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |x| x << amount,
    )
}

/// Each lane shifted right, zero-filled, by `count` modulo the lane width.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn shift_right_unsigned(bits: u128, count: u128, width: u32) -> u128 {
    let amount = (count as u32) & (width - 1);
    each(
        bits,
        width,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |x| x >> amount,
    )
}

/// Each lane shifted right, sign-filled, by `count` modulo the lane width.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn shift_right_signed(bits: u128, count: u128, width: u32) -> u128 {
    let amount = (count as u32) & (width - 1);
    each(
        bits,
        width,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |x| (signed(x, width) >> amount) as u64,
    )
}

/// Each lane's minimum (`greater` false) or maximum (`greater` true) of the pair.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn extrema(left: u128, right: u128, width: u32, sign: bool, greater: bool) -> u128 {
    zip(
        left,
        right,
        width,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |x, y| {
            let (a, b) = (lane_as(x, width, sign), lane_as(y, width, sign));
            let keeps = if greater { a > b } else { a < b };
            if keeps { x } else { y }
        },
    )
}

/// Each lane's saturating sum or difference of the pair.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn saturating(left: u128, right: u128, width: u32, sign: bool, subtract: bool) -> u128 {
    zip(
        left,
        right,
        width,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |x, y| {
            let (a, b) = (lane_as(x, width, sign), lane_as(y, width, sign));
            saturate(if subtract { a - b } else { a + b }, width, sign)
        },
    )
}

/// Each lane's unsigned rounding average of the pair.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn average(left: u128, right: u128, width: u32) -> u128 {
    zip(
        left,
        right,
        width,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |x, y| (x + y + 1) >> 1,
    )
}

/// Q15 fixed-point multiply with rounding and saturation, per i16 lane.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn q15(left: u128, right: u128) -> u128 {
    zip(
        left,
        right,
        I16_BITS,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |x, y| {
            let product = signed(x, I16_BITS) * signed(y, I16_BITS);
            saturate((product + Q15_ROUNDING) >> Q15_SHIFT, I16_BITS, true)
        },
    )
}

/// `indices`' sixteen bytes select from `bits`; an index of 16 or more selects zero.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn swizzle(bits: u128, indices: u128) -> u128 {
    let mut result = 0;
    let mut index = 0;
    while index < V128_BYTES {
        let at = (indices >> (u8::BITS * index)) as u8;
        let byte = if u32::from(at) < V128_BYTES {
            (bits >> (u8::BITS * u32::from(at))) as u8
        } else {
            0
        };
        result |= u128::from(byte) << (u8::BITS * index);
        index += 1;
    }
    result
}

/// `left` and `right`'s bytes, `left` first, selected by `indices` (each taken modulo 32): an index
/// below 16 names a byte of `left`, the rest of `right`. The bytes are indexed, not shifted out of
/// the 128-bit words, so each selected byte is one load.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn shuffle(left: u128, right: u128, indices: [u8; crate::wasm::V128_BYTES]) -> u128 {
    let sources = [left.to_le_bytes(), right.to_le_bytes()];
    let mut bytes = [0u8; crate::wasm::V128_BYTES];
    let mut index = 0;
    while index < crate::wasm::V128_BYTES {
        let at = (indices[index] & SHUFFLE_INDEX_MASK) as usize;
        bytes[index] = sources[at / crate::wasm::V128_BYTES][at % crate::wasm::V128_BYTES];
        index += 1;
    }
    u128::from_le_bytes(bytes)
}

/// Each source lane (`source` bits wide) converted by the scalar rule into a `result`-bit lane; the
/// lanes past the conversion's count stay zero.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn convert_lanes(bits: u128, operator: Conversion, source: u32, result: u32) -> u128 {
    let count = lanes_of(if source > result { source } else { result });
    let mut out = 0;
    let mut index = 0;
    while index < count {
        let at = index as u8;
        out = replace(
            out,
            result,
            at,
            ConcreteWasm.convert(operator, lane(bits, source, at)),
        );
        index += 1;
    }
    out
}

/// The enum and its tag lookup, generated from the operator list: the discriminants are the list's
/// order, from zero.
macro_rules! define_simd_operators {
    ($($name:ident $([$lane:ident])? : $width:expr, $left:ident, $right:expr, $result:ident, $family:ident => |$a:ident, $b:ident, $l:ident| $body:expr;)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[repr(u32)]
        pub enum SimdOperator { $($name,)* }

        impl SimdOperator {
            /// Every operator, by tag.
            pub const ALL: &'static [Self] = &[$(Self::$name,)*];

            /// The operator whose tag is `tag`, in a const context (a row's OP folds to it).
            #[cfg(stencil_build)]
            #[cfg_attr(not(quench_unoptimized), inline(always))]
            pub(crate) const fn from_tag(tag: u32) -> Option<Self> {
                let mut index = 0;
                while index < Self::ALL.len() {
                    if Self::ALL[index] as u32 == tag {
                        return Some(Self::ALL[index]);
                    }
                    index += 1;
                }
                None
            }

            /// The operator on `left` and `right` (a scalar's bits in the low bits), with `lane` its
            /// lane immediate (zero for an operator without one): the result's bits.
            #[cfg_attr(not(quench_unoptimized), inline(always))]
            pub(crate) fn bits(self, left: u128, right: u128, lane: u8) -> u128 {
                match self {
                    $(Self::$name => {
                        let ($a, $b, $l) = (left, right, lane);
                        let _ = (&$a, &$b, &$l);
                        $body
                    },)*
                }
            }
        }
    };
}
super::wasm_lists::simd_operator_list!(define_simd_operators);
