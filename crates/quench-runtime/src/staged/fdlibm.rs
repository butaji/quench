// Platform-independent binary64 approximations used by the shared Math operations.
// See fdlibm.LICENSE for the retained Sun and V8 terms.
// Adapted from V8 src/base/ieee754.cc at Node 26.12's pinned source.
// Copyright (C) 1993 by Sun Microsystems, Inc. All rights reserved.
// Developed at SunSoft, a Sun Microsystems, Inc. business.
// Permission to use, copy, modify, and distribute this software is freely
// granted, provided that this notice is preserved.
// Modified significantly by Google Inc.; Copyright 2016 the V8 project authors.

/// The divisor of an exponent or high word in the cube root's first estimate.
const CUBE_ROOT_DIVISOR: u32 = 3;

// fdlibm high-word biases for normal and scaled subnormal exponents.
// These include its -0.03306235651 correction to the rough cube root.
const CBRT_NORMAL_BIAS: u32 = 715094163;
const CBRT_SUBNORMAL_BIAS: u32 = 696219795;
// Reciprocal cube-root polynomial; retain the intended binary64 bits.
const CBRT_COEFFICIENTS: [f64; 5] = [
    f64::from_bits(0x3ffe03e60f61e692),
    f64::from_bits(0xbffe28e092f02420),
    f64::from_bits(0x3ff9f1604a49d6c2),
    f64::from_bits(0xbfe844cbbee751d9),
    f64::from_bits(0x3fc2b000d4e4edd7),
];
// Round the polynomial estimate away from zero before Newton refinement.
const CBRT_ESTIMATE_SIGNIFICAND_BITS: u32 = 23;
const CBRT_DISCARDED_BITS: u32 = f64::MANTISSA_DIGITS - CBRT_ESTIMATE_SIGNIFICAND_BITS;
const CBRT_ROUND_AWAY_BIAS: u64 = 1_u64 << (CBRT_DISCARDED_BITS + 1);
const CBRT_ROUND_AWAY_MASK: u64 = u64::MAX << CBRT_DISCARDED_BITS;

/// `Math.cbrt`: the cube root of `x`, to within an ulp, with the sign of `x`.
pub(crate) fn cbrt(x: f64) -> f64 {
    let bits = x.to_bits();
    let high = (bits >> u32::BITS) as u32;
    let sign = high & ((-0.0_f64).to_bits() >> u32::BITS) as u32;
    let magnitude = high ^ sign;
    if !x.is_finite() {
        return x + x;
    }
    if x == 0.0 {
        return x;
    }
    let rough = cbrt_rough(x, magnitude);
    let mut t = f64::from_bits(u64::from(sign | rough) << u32::BITS);
    let r = (t * t) * (t / x);
    let [p0, p1, p2, p3, p4] = CBRT_COEFFICIENTS;
    t *= (p0 + r * (p1 + r * p2)) + ((r * r) * r) * (p3 + r * p4);
    t = f64::from_bits((t.to_bits() + CBRT_ROUND_AWAY_BIAS) & CBRT_ROUND_AWAY_MASK);
    let s = t * t;
    let r = x / s;
    let w = t + t;
    let r = (r - t) / (w + r);
    t + t * r
}

/// The high word of `cbrt`'s rough estimate for a nonzero finite `x`, from the high word's
/// `magnitude`: fdlibm's biased third of it, with the subnormal exponents scaled up first.
fn cbrt_rough(x: f64, magnitude: u32) -> u32 {
    if x.abs() < f64::MIN_POSITIVE {
        let scaled = x * ((1_u64 << (f64::MANTISSA_DIGITS + 1)) as f64);
        let high = (scaled.abs().to_bits() >> u32::BITS) as u32;
        high / CUBE_ROOT_DIVISOR + CBRT_SUBNORMAL_BIAS
    } else {
        magnitude / CUBE_ROOT_DIVISOR + CBRT_NORMAL_BIAS
    }
}

/// `Math.atan`: the arc tangent of `value` in radians, from libm.
pub(crate) fn atan(value: f64) -> f64 {
    libm::atan(value)
}

/// The low word of pi, as fdlibm's `atan2` adds it.
const FDLIBM_PI_LO: f64 = f64::from_bits(0x3ca1a62633145c07);
/// fdlibm changes quadrant reconstruction beyond this exponent separation.
const FDLIBM_LARGE_RATIO_EXPONENT: i32 = 60;
/// Three quarters of pi, the angle of a point at infinity in the third quadrant.
const FDLIBM_THREE_QUARTER_PI_FACTOR: f64 = 3.0;

/// `Math.atan2`: the angle of the point (`x`, `y`) in radians, in `[-π, π]`, from fdlibm's
/// quadrant reconstruction over `atan`.
pub(crate) fn atan2(y: f64, x: f64) -> f64 {
    const HIGH_WORD_FRACTION_BITS: u32 = crate::float_layout::BINARY64.fraction_bits - u32::BITS;
    use core::f64::consts::FRAC_PI_2;
    if let Some(angle) = atan2_special(y, x) {
        return angle;
    }
    let x_high = (x.abs().to_bits() >> u32::BITS) as i32;
    let y_high = (y.abs().to_bits() >> u32::BITS) as i32;
    let ratio_exponent = (y_high - x_high) >> HIGH_WORD_FRACTION_BITS;
    if ratio_exponent > FDLIBM_LARGE_RATIO_EXPONENT {
        return FRAC_PI_2.copysign(y);
    }
    let z = if x.is_sign_negative() && ratio_exponent < -FDLIBM_LARGE_RATIO_EXPONENT {
        0.0
    } else {
        atan((y / x).abs())
    };
    atan2_quadrant(x, y, z)
}

/// The angle of `Math.atan2` for a point that is NaN, on an axis, at infinity, or whose `x` is
/// one: `None` for a finite point off the axes, which the quotient's `atan` reconstructs.
fn atan2_special(y: f64, x: f64) -> Option<f64> {
    use core::f64::consts::{FRAC_PI_2, PI};
    if x.is_nan() || y.is_nan() {
        return Some(x + y);
    }
    if x == 1.0 {
        return Some(atan(y));
    }
    if y == 0.0 {
        return Some(if x.is_sign_negative() {
            PI.copysign(y)
        } else {
            y
        });
    }
    if x == 0.0 {
        return Some(FRAC_PI_2.copysign(y));
    }
    if x.is_infinite() {
        return Some(infinite_x_magnitude(x, y).copysign(y));
    }
    if y.is_infinite() {
        return Some(FRAC_PI_2.copysign(y));
    }
    None
}

/// The magnitude of the angle of a point whose `x` is infinite, before `y`'s sign is applied: a
/// quarter turn of `y` infinite, else the half or no turn `x`'s sign picks.
fn infinite_x_magnitude(x: f64, y: f64) -> f64 {
    use core::f64::consts::{FRAC_PI_4, PI};
    if y.is_infinite() {
        if x.is_sign_negative() {
            FDLIBM_THREE_QUARTER_PI_FACTOR * FRAC_PI_4
        } else {
            FRAC_PI_4
        }
    } else if x.is_sign_negative() {
        PI
    } else {
        0.0
    }
}

/// The angle `z` of `|y / x|` moved into the quadrant of the point (`x`, `y`), for a finite point
/// off the axes.
fn atan2_quadrant(x: f64, y: f64, z: f64) -> f64 {
    use core::f64::consts::PI;
    if !x.is_sign_negative() {
        z.copysign(y)
    } else if y.is_sign_negative() {
        (z - FDLIBM_PI_LO) - PI
    } else {
        PI - (z - FDLIBM_PI_LO)
    }
}
