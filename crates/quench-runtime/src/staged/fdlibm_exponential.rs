// Platform-independent binary64 approximations used by the shared Math operations.
// See fdlibm.LICENSE for the retained Sun and V8 terms.
// Adapted from V8 src/base/ieee754.cc at V8 12.4.254.21 (Node 22).
// Copyright (C) 1993 by Sun Microsystems, Inc. All rights reserved.
// Developed at SunSoft, a Sun Microsystems, Inc. business.
// Permission to use, copy, modify, and distribute this software is freely
// granted, provided that this notice is preserved.
// Modified significantly by Google Inc.; Copyright 2016 the V8 project authors.

#[path = "fdlibm_exponential/log.rs"]
mod log;
#[path = "fdlibm_exponential/pow.rs"]
mod pow;
#[path = "fdlibm_exponential/sqrt.rs"]
mod sqrt;

pub(crate) use self::log::log;
pub(crate) use self::pow::pow;

use crate::float_layout::{BINARY64, power_of_two};

/// The sign bit of a binary64 value, which `fabs` clears.
const F64_SIGN_BIT: u64 = BINARY64.sign_bit();
/// The sign bit of a high word, which `root` tests and `pow` joins to a word.
const WORD_SIGN: u32 = crate::float_layout::high_word(BINARY64.sign_bit());
/// The high word of `+Infinity`, which is also the all-ones exponent field of a binary64.
const INF_HIGH: i32 = crate::float_layout::high_word(BINARY64.infinity()) as i32;
/// The high word of `1.0`.
const ONE_HIGH: i32 = crate::float_layout::high_word(power_of_two(0).to_bits()) as i32;
/// The high word of `0.5`.
const HALF_HIGH: i32 = crate::float_layout::high_word(power_of_two(-1).to_bits()) as i32;
/// The implicit leading bit of a normal significand, as a high-word bit (`2^20`).
const HIDDEN_BIT: i32 = crate::float_layout::high_word(BINARY64.implicit_bit()) as i32;
/// The mantissa bits of a high word: its low 20 bits.
const HIGH_MANTISSA_MASK: i32 = crate::float_layout::high_word(BINARY64.fraction_mask()) as i32;
/// The mask that clears a high word's sign bit.
const HIGH_ABS_MASK: i32 = crate::float_layout::high_word(BINARY64.magnitude_mask()) as i32;
/// The shift from a high word to its exponent field, past the 20 mantissa bits.
const HIGH_EXP_SHIFT: i32 = (BINARY64.fraction_bits - u32::BITS) as i32;
/// The exponent bias (`0x3ff`): the field value of `2^0`, which is also the largest exponent step.
const EXP_BIAS: i32 = BINARY64.bias();
/// The smallest normal binary64 exponent, `1 - EXP_BIAS`.
const MIN_EXP: i32 = 1 - EXP_BIAS;
/// The significand bits of a binary64, its implicit leading one included.
const SIGNIFICAND_BITS: i32 = f64::MANTISSA_DIGITS as i32;
/// The stored mantissa bits of a binary64, the shift of its exponent field in a 64-bit word.
const MANTISSA_BITS: i32 = BINARY64.fraction_bits as i32;
/// `1e-300`: squaring it underflows to zero, and adding it to `1` picks a rounding direction.
const TINY: f64 = f64::from_bits(0x01a5_6e1f_c2f8_f359);
/// `0.5`.
const ONE_HALF: f64 = 0.5;
/// `2.0`.
const TWO: f64 = 2.0;

/// The high 32 bits of the binary64 representation of `x`.
fn high_word(x: f64) -> u32 {
    crate::float_layout::high_word(x.to_bits())
}

/// The low 32 bits of the binary64 representation of `x`.
fn low_word(x: f64) -> u32 {
    x.to_bits() as u32
}

/// `x` with its high 32 bits replaced by `high`, keeping its low word.
fn with_high_word(x: f64, high: u32) -> f64 {
    f64::from_bits((u64::from(high) << u32::BITS) | u64::from(low_word(x)))
}

/// `x` with its low 32 bits replaced by `low`, keeping its high word.
fn with_low_word(x: f64, low: u32) -> f64 {
    f64::from_bits((x.to_bits() & (u64::MAX << u32::BITS)) | u64::from(low))
}

/// The absolute value of `x`, by clearing its sign bit.
fn fabs(x: f64) -> f64 {
    f64::from_bits(x.to_bits() & !F64_SIGN_BIT)
}

/// `2^1023`, the largest power of two that `scalbn` applies in one step.
const SCALBN_UP: f64 = f64::from_bits(0x7fe0_0000_0000_0000);
/// `2^-1022 * 2^53`, which scales down by the smallest normal exponent and by 2^53 at once,
/// so that a subnormal result is not rounded twice.
const SCALBN_DOWN: f64 = f64::from_bits(0x0360_0000_0000_0000);

/// `x * 2^n` for any `n`, scaling in steps so that no intermediate result is out of range.
fn scalbn(x: f64, n: i32) -> f64 {
    let mut y = x;
    let mut n = n;
    if n > EXP_BIAS {
        y *= SCALBN_UP;
        n -= EXP_BIAS;
        if n > EXP_BIAS {
            y *= SCALBN_UP;
            n -= EXP_BIAS;
            if n > EXP_BIAS {
                n = EXP_BIAS;
            }
        }
    } else if n < MIN_EXP {
        y *= SCALBN_DOWN;
        n += -MIN_EXP - SIGNIFICAND_BITS;
        if n < MIN_EXP {
            y *= SCALBN_DOWN;
            n += -MIN_EXP - SIGNIFICAND_BITS;
            if n < MIN_EXP {
                n = MIN_EXP;
            }
        }
    }
    y * f64::from_bits(((EXP_BIAS + n) as u64) << MANTISSA_BITS)
}

/// `Number::exponentiate` (JavaScript `**` and `Math.pow`). NaN exponents, `(+-1) ** +-Infinity`,
/// and the other JavaScript edge cases are handled by `pow`, which follows V8's special cases.
pub(crate) fn power(base: f64, exponent: f64) -> f64 {
    pow(base, exponent)
}
