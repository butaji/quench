//! Pure no_std double-precision math intrinsics (`sqrt`, `sin`, `cos`, `pow`).

use core::arch::asm;

const SIGN_MASK_U64: u64 = !(1_u64 << 63);
const TWO_PI: f64 = core::f64::consts::TAU;
const HALF_PI: f64 = core::f64::consts::FRAC_PI_2;
const INV_TWO_PI: f64 = 1.0 / TWO_PI;
const QUADRANT_MOD: i64 = 4;
const QUADRANT_ONE: i64 = 1;
const QUADRANT_TWO: i64 = 2;
const QUADRANT_THREE: i64 = 3;
const LN_2: f64 = core::f64::consts::LN_2;
const INV_LN_2: f64 = 1.0 / LN_2;
const EXP_MASK: u64 = 0x7FF;
const EXP_SHIFT: u32 = 52;
const EXP_BIAS: i64 = 1023;
const MANT_MASK: u64 = (1_u64 << 52) - 1;
const EXP_HALF_UNIT: u64 = (EXP_BIAS as u64) << EXP_SHIFT;
const SQRT_HALF: f64 = core::f64::consts::FRAC_1_SQRT_2;
const EXP_MIN_ARG: f64 = -745.0;
const EXP_MAX_ARG: f64 = 709.0;

#[inline]
pub fn abs_f64(x: f64) -> f64 {
    f64::from_bits(x.to_bits() & SIGN_MASK_U64)
}

#[inline]
pub fn sqrt_f64(mut x: f64) -> f64 {
    unsafe {
        asm!("sqrtsd {x}, {x}", x = inout(xmm_reg) x, options(pure, nomem, nostack));
    }
    x
}

pub fn sin_f64(x: f64) -> f64 {
    if x != x || abs_f64(x) == f64::INFINITY {
        return f64::NAN;
    }
    let (q, r) = reduce_quadrant(x);
    match q {
        0 => sin_poly(r),
        QUADRANT_ONE => cos_poly(r),
        QUADRANT_TWO => -sin_poly(r),
        _ => -cos_poly(r),
    }
}

pub fn cos_f64(x: f64) -> f64 {
    if x != x || abs_f64(x) == f64::INFINITY {
        return f64::NAN;
    }
    let (q, r) = reduce_quadrant(x);
    match q {
        0 => cos_poly(r),
        QUADRANT_ONE => -sin_poly(r),
        QUADRANT_TWO => -cos_poly(r),
        _ => sin_poly(r),
    }
}

fn reduce_quadrant(x: f64) -> (i64, f64) {
    const ROUND_HALF: f64 = 0.5;
    let n = crate::val::floor_f64(x / HALF_PI + ROUND_HALF) as i64;
    let r = x - (n as f64) * HALF_PI;
    (n.rem_euclid(QUADRANT_MOD), r)
}

fn sin_poly(x: f64) -> f64 {
    const S1: f64 = -1.666_666_666_666_663_2e-1;
    const S2: f64 = 8.333_333_333_322_49e-3;
    const S3: f64 = -1.984_126_982_985_795e-4;
    const S4: f64 = 2.755_731_370_707_006_8e-6;
    const S5: f64 = -2.505_076_025_340_686_3e-8;
    const S6: f64 = 1.589_690_995_211_55e-10;
    let x2 = x * x;
    let poly = S1 + x2 * (S2 + x2 * (S3 + x2 * (S4 + x2 * (S5 + x2 * S6))));
    x + x * x2 * poly
}

fn cos_poly(x: f64) -> f64 {
    const HALF: f64 = 0.5;
    const C1: f64 = 4.166_666_666_666_66e-2;
    const C2: f64 = -1.388_888_888_887_411e-3;
    const C3: f64 = 2.480_158_728_947_673e-5;
    const C4: f64 = -2.755_731_435_139_066_3e-7;
    const C5: f64 = 2.087_572_321_298_174_8e-9;
    const C6: f64 = -1.135_964_755_778_819_5e-11;
    let x2 = x * x;
    let poly = C1 + x2 * (C2 + x2 * (C3 + x2 * (C4 + x2 * (C5 + x2 * C6))));
    1.0 - HALF * x2 + x2 * x2 * poly
}

pub fn exp_f64(x: f64) -> f64 {
    const P1: f64 = 0.5;
    const P2: f64 = 1.666_666_666_666_660_2e-1;
    const P3: f64 = 4.166_666_666_666_666_4e-2;
    const P4: f64 = 8.333_333_333_333_333e-3;
    const P5: f64 = 1.388_888_888_888_889e-3;
    const P6: f64 = 1.984_126_984_126_984e-4;
    if x != x {
        return f64::NAN;
    }
    if x < EXP_MIN_ARG {
        return 0.0;
    }
    if x > EXP_MAX_ARG {
        return f64::INFINITY;
    }
    let k = crate::val::floor_f64(x * INV_LN_2 + P1) as i64;
    let r = x - (k as f64) * LN_2;
    let poly = 1.0 + r * (1.0 + r * (P1 + r * (P2 + r * (P3 + r * (P4 + r * (P5 + r * P6))))));
    scale_pow2(poly, k)
}

pub fn ln_f64(x: f64) -> f64 {
    const TWO: f64 = 2.0;
    const THREE: f64 = 3.0;
    const FIVE: f64 = 5.0;
    const SEVEN: f64 = 7.0;
    const NINE: f64 = 9.0;
    if x != x || x < 0.0 {
        return f64::NAN;
    }
    if x == 0.0 {
        return f64::NEG_INFINITY;
    }
    if x == f64::INFINITY {
        return f64::INFINITY;
    }
    let bits = x.to_bits();
    let mut k = ((bits >> EXP_SHIFT) & EXP_MASK) as i64 - EXP_BIAS;
    let mut m = f64::from_bits((bits & MANT_MASK) | EXP_HALF_UNIT);
    if m < SQRT_HALF {
        m *= TWO;
        k -= 1;
    }
    let y = (m - 1.0) / (m + 1.0);
    let y2 = y * y;
    let sum = 1.0 + y2 * (1.0 / THREE + y2 * (1.0 / FIVE + y2 * (1.0 / SEVEN + y2 * (1.0 / NINE))));
    TWO * y * sum + (k as f64) * LN_2
}

fn scale_pow2(val: f64, exp: i64) -> f64 {
    let shifted = ((exp + EXP_BIAS) as u64) << EXP_SHIFT;
    val * f64::from_bits(shifted)
}

pub fn pow_f64(base: f64, exp: f64) -> f64 {
    if exp == 0.0 {
        return 1.0;
    }
    if base <= 0.0 {
        return f64::NAN;
    }
    let _ = INV_TWO_PI;
    exp_f64(exp * ln_f64(base))
}
