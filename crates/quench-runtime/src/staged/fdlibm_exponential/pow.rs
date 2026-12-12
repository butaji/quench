//! `Math.pow`: V8's `base::ieee754::pow` (fdlibm's algorithm with V8's changes), as its edge cases,
//! the log2 of the base and the exp2 of the scaled product.

use super::sqrt::root;
use super::*;

/// `1e300`: squaring it overflows to infinity.
const POW_HUGE: f64 = f64::from_bits(0x7e37_e43c_8800_759c);
/// `2^53`, which `pow` multiplies in to normalize a subnormal `x`.
const POW_TWO53: f64 = f64::from_bits(0x4340_0000_0000_0000);
/// The interval centers `1.0` and `1.5` that `pow` uses for `x`'s significand.
const POW_BP: [f64; 2] = [1.0, 1.5];
/// High parts of `log2` of the interval centers, for `pow`'s table lookup.
const POW_DP_H: [f64; 2] = [0.0, f64::from_bits(0x3fe2_b803_4000_0000)];
/// Low parts of `log2` of the interval centers, for `pow`'s table lookup.
const POW_DP_L: [f64; 2] = [0.0, f64::from_bits(0x3e4c_fdeb_43cf_d006)];
/// The reduced-argument polynomial coefficient `L1` for `(3/2)*(log(x) - 2s - 2/3*s^3)`.
const POW_L1: f64 = f64::from_bits(0x3fe3_3333_3333_3303);
/// The polynomial coefficient `L2` for `(3/2)*(log(x) - 2s - 2/3*s^3)`.
const POW_L2: f64 = f64::from_bits(0x3fdb_6db6_db6f_abff);
/// The polynomial coefficient `L3` for `(3/2)*(log(x) - 2s - 2/3*s^3)`.
const POW_L3: f64 = f64::from_bits(0x3fd5_5555_518f_264d);
/// The polynomial coefficient `L4` for `(3/2)*(log(x) - 2s - 2/3*s^3)`.
const POW_L4: f64 = f64::from_bits(0x3fd1_7460_a91d_4101);
/// The polynomial coefficient `L5` for `(3/2)*(log(x) - 2s - 2/3*s^3)`.
const POW_L5: f64 = f64::from_bits(0x3fcd_864a_93c9_db65);
/// The polynomial coefficient `L6` for `(3/2)*(log(x) - 2s - 2/3*s^3)`.
const POW_L6: f64 = f64::from_bits(0x3fca_7e28_4a45_4eef);
/// The `exp2` polynomial coefficient `P1`.
const POW_P1: f64 = f64::from_bits(0x3fc5_5555_5555_553e);
/// The `exp2` polynomial coefficient `P2`.
const POW_P2: f64 = f64::from_bits(0xbf66_c16c_16be_bd93);
/// The `exp2` polynomial coefficient `P3`.
const POW_P3: f64 = f64::from_bits(0x3f11_566a_af25_de2c);
/// The `exp2` polynomial coefficient `P4`.
const POW_P4: f64 = f64::from_bits(0xbebb_bd41_c5d2_6bf1);
/// The `exp2` polynomial coefficient `P5`.
const POW_P5: f64 = f64::from_bits(0x3e66_3769_72be_a4d0);
/// `ln 2` in binary64, for the final `exp2` reconstruction.
const POW_LG2: f64 = f64::from_bits(0x3fe6_2e42_fefa_39ef);
/// The high part of `ln 2` with trailing zero bits, for the final `exp2` reconstruction.
const POW_LG2_H: f64 = f64::from_bits(0x3fe6_2e43_0000_0000);
/// The low part of `ln 2`, the tail of `POW_LG2_H`.
const POW_LG2_L: f64 = f64::from_bits(0xbe20_5c61_0ca8_6c39);
/// Overflow threshold for the low part of `z`: `-(1024 - log2(ovfl + 0.5ulp))`.
const POW_OVT: f64 = f64::from_bits(0x3c97_1547_652b_82fe);
/// `2/(3 ln 2)`, the constant multiplying the `log2` estimate.
const POW_CP: f64 = f64::from_bits(0x3fee_c709_dc3a_03fd);
/// The high part of `POW_CP`, with 32 trailing zero bits.
const POW_CP_H: f64 = f64::from_bits(0x3fee_c709_e000_0000);
/// The tail of `POW_CP_H`, so that `POW_CP_H + POW_CP_L` is `POW_CP`.
const POW_CP_L: f64 = f64::from_bits(0xbe3e_2fe0_145b_01f5);
/// `1/ln 2`, for the small-`|x - 1|` branch.
const POW_IVLN2: f64 = f64::from_bits(0x3ff7_1547_652b_82fe);
/// The high part of `1/ln 2` with 21 significant bits.
const POW_IVLN2_H: f64 = f64::from_bits(0x3ff7_1547_6000_0000);
/// The tail of `1/ln 2`.
const POW_IVLN2_L: f64 = f64::from_bits(0x3e54_ae0b_f85d_df44);
/// `1/3`, the third term of `log(1 + t)` for the small-`|x - 1|` branch.
const POW_THIRD: f64 = 0.333_333_333_333_333_3;
/// `1/4`, the fourth term of `log(1 + t)` for the small-`|x - 1|` branch.
const ONE_QUARTER: f64 = 0.25;
/// `3.0`, the constant of the `t_h` split of the log2 estimate.
const POW_THREE: f64 = 3.0;
/// The high word of `2^53`: a `|y|` at or above it is an even integer.
const TWO53_HIGH: i32 = crate::float_layout::high_word(power_of_two(53).to_bits()) as i32;
/// The high word of `2^31`: a `|y|` above it is huge.
const Y_HUGE_HIGH: i32 = crate::float_layout::high_word(power_of_two(31).to_bits()) as i32;
/// The high word of `2^64`: a `|y|` above it overflows or underflows for any base away from one.
const Y_OVER_2_64_HIGH: i32 = crate::float_layout::high_word(power_of_two(64).to_bits()) as i32;
/// The largest high word below `1.0`.
const BELOW_ONE_HIGH: i32 = crate::float_layout::high_word(power_of_two(0).to_bits()) as i32 - 1;
/// The high word of `2.0`.
const TWO_HIGH: i32 = crate::float_layout::high_word(power_of_two(1).to_bits()) as i32;
/// The significand bound at or below which the base uses the interval centered on `1.0`.
const SIGNIFICAND_SPLIT_LOW: i32 = 0x3988E;
/// The significand bound below which the base uses the interval centered on `1.5`.
const SIGNIFICAND_SPLIT_HIGH: i32 = 0xBB67A;
/// The bit that `t_h` sets in the high word of `ax + bp[k]`.
const T_HIGH_BIT: u32 = 0x2000_0000;
/// The rounding bump that `t_h` adds to its high word.
const T_HIGH_BUMP: u32 = 0x0008_0000;
/// The shift that places the interval index `k` in `t_h`'s high word.
const T_HIGH_KSHIFT: u32 = 18;
/// The high word of `1024`: a product at or above it overflows.
const Z_OVERFLOW_HIGH: i32 = 0x4090_0000;
/// The high word of `1075` (its magnitude): a product at or below `-1075` underflows.
const Z_UNDERFLOW_HIGH: i32 = 0x4090_cc00;
/// The `yisint` code of an even integer exponent; an odd integer exponent is `1`.
const YISINT_EVEN: i32 = 2;

/// The words of `x` and `y` that `pow`'s edge cases read: the high and low words, and the high
/// words with their sign bits cleared.
#[derive(Clone, Copy)]
struct PowWords {
    hx: i32,
    lx: u32,
    hy: i32,
    ly: u32,
    ix: i32,
    iy: i32,
}

impl PowWords {
    fn of(x: f64, y: f64) -> Self {
        let hx = high_word(x) as i32;
        let hy = high_word(y) as i32;
        Self {
            hx,
            lx: low_word(x),
            hy,
            ly: low_word(y),
            ix: hx & HIGH_ABS_MASK,
            iy: hy & HIGH_ABS_MASK,
        }
    }
}

/// `Math.pow`: `x` raised to the power `y`, as V8 12.4's `base::ieee754::pow`, which is fdlibm's
/// algorithm with V8's changes. It already returns JavaScript's results for NaN exponents and for
/// `(+-1) ** +-Infinity` (NaN), so `power` is this same function.
pub(crate) fn pow(x: f64, y: f64) -> f64 {
    let w = PowWords::of(x, y);
    if let Some(z) = trivial_pow(x, y, w) {
        return z;
    }
    let yisint = exponent_integrality(w);
    if let Some(z) = special_exponent(x, y, w) {
        return z;
    }
    let ax = fabs(x);
    if let Some(z) = special_base(ax, w, yisint) {
        return z;
    }
    let Some(s) = result_sign(w.hx, yisint) else {
        return f64::NAN;
    };
    let (t1, t2) = if w.iy > Y_HUGE_HIGH {
        if let Some(z) = huge_exponent_result(w, s) {
            return z;
        }
        near_one_log(ax)
    } else {
        general_log2(ax, w.ix)
    };
    let (p_h, p_l, z) = exponent_product(y, t1, t2);
    let j = (z.to_bits() >> u32::BITS) as i32;
    let i = z.to_bits() as i32;
    if let Some(bounded) = product_bounds(s, p_h, p_l, z, j, i) {
        return bounded;
    }
    exp2_scaled(s, p_h, p_l, j)
}

/// `pow` for a zero exponent (`1`) and for a NaN operand (`x + y`), or `None`.
fn trivial_pow(x: f64, y: f64, w: PowWords) -> Option<f64> {
    if ((w.iy as u32) | w.ly) == 0 {
        return Some(1.0);
    }
    if w.ix > INF_HIGH
        || (w.ix == INF_HIGH && w.lx != 0)
        || w.iy > INF_HIGH
        || (w.iy == INF_HIGH && w.ly != 0)
    {
        return Some(x + y);
    }
    None
}

/// Whether `y` is an integer when `x` is negative, and its parity: `0` for a non-integer, `1` for
/// an odd integer and `YISINT_EVEN` for an even one.
fn exponent_integrality(w: PowWords) -> i32 {
    if w.hx >= 0 {
        return 0;
    }
    if w.iy >= TWO53_HIGH {
        return YISINT_EVEN;
    }
    if w.iy < ONE_HIGH {
        return 0;
    }
    let k = (w.iy >> HIGH_EXP_SHIFT) - EXP_BIAS;
    if k > HIGH_EXP_SHIFT {
        let j = (w.ly >> (MANTISSA_BITS - k)) as i32;
        if (j << (MANTISSA_BITS - k)) == (w.ly as i32) {
            return YISINT_EVEN - (j & 1);
        }
    } else if w.ly == 0 {
        let j = w.iy >> (HIGH_EXP_SHIFT - k);
        if (j << (HIGH_EXP_SHIFT - k)) == w.iy {
            return YISINT_EVEN - (j & 1);
        }
    }
    0
}

/// `pow` for an exponent that is exactly `Infinity`, `1`, `2` or `0.5` (with `x >= 0` for the
/// square root), or `None`.
fn special_exponent(x: f64, y: f64, w: PowWords) -> Option<f64> {
    if w.ly != 0 {
        return None;
    }
    if w.iy == INF_HIGH {
        return Some(infinite_exponent(y, w));
    }
    if w.iy == ONE_HIGH {
        return Some(if w.hy < 0 { 1.0 / x } else { x });
    }
    if w.hy == TWO_HIGH {
        return Some(x * x);
    }
    if w.hy == HALF_HIGH && w.hx >= 0 {
        return Some(root(x));
    }
    None
}

/// `pow` for an infinite exponent `y`: `(+-1) ** +-Infinity` is NaN, and otherwise the base's
/// magnitude decides between infinity and zero.
fn infinite_exponent(y: f64, w: PowWords) -> f64 {
    if ((w.ix - ONE_HIGH) | (w.lx as i32)) == 0 {
        core::ops::Sub::sub(y, y)
    } else if w.ix >= ONE_HIGH {
        if w.hy >= 0 { y } else { 0.0 }
    } else if w.hy < 0 {
        -y
    } else {
        0.0
    }
}

/// `pow` for a base of zero, of infinity, or of magnitude one, or `None`.
fn special_base(ax: f64, w: PowWords, yisint: i32) -> Option<f64> {
    if w.lx != 0 || !(w.ix == INF_HIGH || w.ix == 0 || w.ix == ONE_HIGH) {
        return None;
    }
    let mut z = ax;
    if w.hy < 0 {
        z = 1.0 / z;
    }
    if w.hx < 0 {
        if ((w.ix - ONE_HIGH) | yisint) == 0 {
            z = f64::NAN;
        } else if yisint == 1 {
            z = -z;
        }
    }
    Some(z)
}

/// The sign of the result: `-1` for a negative base raised to an odd integer, `+1` otherwise; or
/// `None` (NaN) for a negative base raised to a non-integer.
fn result_sign(hx: i32, yisint: i32) -> Option<f64> {
    let n0 = (hx >> (i32::BITS - 1)) + 1;
    if (n0 | yisint) == 0 {
        return None;
    }
    Some(if (n0 | (yisint - 1)) == 0 { -1.0 } else { 1.0 })
}

/// `pow` for `|y|` above `2^31`: the result when it overflows or underflows, or `None` when the
/// base is close enough to one that the log must be computed.
fn huge_exponent_result(w: PowWords, s: f64) -> Option<f64> {
    if w.iy > Y_OVER_2_64_HIGH {
        if w.ix <= BELOW_ONE_HIGH {
            return Some(if w.hy < 0 {
                POW_HUGE * POW_HUGE
            } else {
                TINY * TINY
            });
        }
        if w.ix >= ONE_HIGH {
            return Some(if w.hy > 0 {
                POW_HUGE * POW_HUGE
            } else {
                TINY * TINY
            });
        }
    }
    if w.ix < BELOW_ONE_HIGH {
        return Some(if w.hy < 0 {
            s * POW_HUGE * POW_HUGE
        } else {
            s * TINY * TINY
        });
    }
    if w.ix > ONE_HIGH {
        return Some(if w.hy > 0 {
            s * POW_HUGE * POW_HUGE
        } else {
            s * TINY * TINY
        });
    }
    None
}

/// `(t1, t2)` with `t1 + t2 = log(ax)` for a base `ax` close to one, where `log(1 + t)` is
/// expanded as `t - t^2/2 + t^3/3 - t^4/4`.
fn near_one_log(ax: f64) -> (f64, f64) {
    let t = ax - 1.0;
    let w = (t * t) * (ONE_HALF - t * (POW_THIRD - t * ONE_QUARTER));
    let u = POW_IVLN2_H * t;
    let v = t * POW_IVLN2_L - w * POW_IVLN2;
    let t1 = with_low_word(u + v, 0);
    (t1, v - (t1 - u))
}

/// `(t1, t2)` with `t1 + t2 = log2(|x|)` for the general base: `|x|` is normalized, split into
/// its interval, and reduced.
fn general_log2(ax: f64, ix: i32) -> (f64, f64) {
    let (ax, ix, n) = normalize_subnormal(ax, ix);
    let (ix, k, n) = significand_interval(ix, n);
    let ax = with_high_word(ax, ix as u32);
    let (ss, s_h, s_l) = ss_split(ax, ix, k);
    log2_from_series(ss, s_h, s_l, n, k)
}

/// `|x|` scaled into the normal range with its high word, and the binary exponent `n` of `|x|`
/// as it stands after the scaling.
fn normalize_subnormal(ax: f64, ix: i32) -> (f64, i32, i32) {
    let (ax, ix, n) = if ix < HIDDEN_BIT {
        let ax = ax * POW_TWO53;
        (ax, high_word(ax) as i32, -SIGNIFICAND_BITS)
    } else {
        (ax, ix, 0)
    };
    (ax, ix, n + ((ix >> HIGH_EXP_SHIFT) - EXP_BIAS))
}

/// The significand word of `|x|` moved into the interval it falls in, with that interval's index
/// `k` and the binary exponent `n` adjusted to match.
fn significand_interval(ix: i32, n: i32) -> (i32, usize, i32) {
    let j = ix & HIGH_MANTISSA_MASK;
    if j <= SIGNIFICAND_SPLIT_LOW {
        (j | ONE_HIGH, 0, n)
    } else if j < SIGNIFICAND_SPLIT_HIGH {
        (j | ONE_HIGH, 1, n)
    } else {
        ((j | ONE_HIGH) - HIDDEN_BIT, 0, n + 1)
    }
}

/// `ss = s_h + s_l = (x - 1)/(x + 1)` for `ax` against the interval centre `bp[k]`, as its high
/// and low parts.
fn ss_split(ax: f64, ix: i32, k: usize) -> (f64, f64, f64) {
    let u = ax - POW_BP[k];
    let v = 1.0 / (ax + POW_BP[k]);
    let ss = u * v;
    let s_h = with_low_word(ss, 0);
    // t_h = ax + bp[k], high part; t_l is the tail.
    let t_h = with_high_word(
        0.0,
        (((ix as u32) >> 1) | T_HIGH_BIT) + T_HIGH_BUMP + ((k as u32) << T_HIGH_KSHIFT),
    );
    let t_l = ax - (t_h - POW_BP[k]);
    let s_l = v * ((u - s_h * t_h) - s_h * t_l);
    (ss, s_h, s_l)
}

/// `(t1, t2)` with `t1 + t2 = log2(ax)` from `ss = s_h + s_l`, the binary exponent `n` and the
/// interval index `k`, by the reduced polynomial in `ss^2`.
fn log2_from_series(ss: f64, s_h: f64, s_l: f64, n: i32, k: usize) -> (f64, f64) {
    let s2 = ss * ss;
    let mut r = s2
        * s2
        * (POW_L1 + s2 * (POW_L2 + s2 * (POW_L3 + s2 * (POW_L4 + s2 * (POW_L5 + s2 * POW_L6)))));
    r += s_l * (s_h + ss);
    let s2 = s_h * s_h;
    let t_h = with_low_word(POW_THREE + s2 + r, 0);
    let t_l = r - ((t_h - POW_THREE) - s2);
    // u + v = ss * (1 + ...).
    let u = s_h * t_h;
    let v = s_l * t_h + t_l * ss;
    // 2/(3 log2) * (ss + ...).
    let p_h = with_low_word(u + v, 0);
    let p_l = v - (p_h - u);
    let z_h = POW_CP_H * p_h;
    let z_l = POW_CP_L * p_h + p_l * POW_CP + POW_DP_L[k];
    // log2(ax) = n + dp_h + z_h + z_l.
    let t = n as f64;
    let t1 = with_low_word(((z_h + z_l) + POW_DP_H[k]) + t, 0);
    let t2 = z_l - (((t1 - t) - POW_DP_H[k]) - z_h);
    (t1, t2)
}

/// `y * (t1 + t2)` split into a high part `p_h` and a low part `p_l`, and their sum `z`.
fn exponent_product(y: f64, t1: f64, t2: f64) -> (f64, f64, f64) {
    let y1 = with_low_word(y, 0);
    let p_l = (y - y1) * t1 + y * t2;
    let p_h = y1 * t1;
    (p_h, p_l, p_l + p_h)
}

/// `pow`'s result when the exponent product `z` (high word `j`, low word `i`) overflows or
/// underflows, or `None` when `2^z` is representable.
fn product_bounds(s: f64, p_h: f64, p_l: f64, z: f64, j: i32, i: i32) -> Option<f64> {
    if j >= Z_OVERFLOW_HIGH {
        if ((j - Z_OVERFLOW_HIGH) | i) != 0 {
            return Some(s * POW_HUGE * POW_HUGE);
        }
        if p_l + POW_OVT > z - p_h {
            return Some(s * POW_HUGE * POW_HUGE);
        }
    } else if (j & HIGH_ABS_MASK) >= Z_UNDERFLOW_HIGH {
        if ((j as u32).wrapping_sub(WORD_SIGN | Z_UNDERFLOW_HIGH as u32) | (i as u32)) != 0 {
            return Some(s * TINY * TINY);
        }
        if p_l <= z - p_h {
            return Some(s * TINY * TINY);
        }
    }
    None
}

/// The integer `n` nearest to `z` (high word `j`) and `p_h` less its high part, when `|z| > 0.5`;
/// otherwise `n = 0` and `p_h` is unchanged.
fn nearest_integer(j: i32, p_h: f64) -> (i32, f64) {
    let i = j & HIGH_ABS_MASK;
    if i <= HALF_HIGH {
        return (0, p_h);
    }
    let k = (i >> HIGH_EXP_SHIFT) - EXP_BIAS;
    let n = j + (HIDDEN_BIT >> (k + 1));
    let k = ((n & HIGH_ABS_MASK) >> HIGH_EXP_SHIFT) - EXP_BIAS;
    let t = with_high_word(0.0, (n & !(HIGH_MANTISSA_MASK >> k)) as u32);
    let n = ((n & HIGH_MANTISSA_MASK) | HIDDEN_BIT) >> (HIGH_EXP_SHIFT - k);
    (if j < 0 { -n } else { n }, p_h - t)
}

/// `2^z` for `z = p_h + p_l` with `|z| <= 1/2`, as the mantissa `1 + z - r` of its polynomial.
fn exp2_fraction(p_h: f64, p_l: f64) -> f64 {
    let t = with_low_word(p_l + p_h, 0);
    let u = t * POW_LG2_H;
    let v = (p_l - (t - p_h)) * POW_LG2 + t * POW_LG2_L;
    let z = u + v;
    let w = v - (z - u);
    let t = z * z;
    let t1 = z - t * (POW_P1 + t * (POW_P2 + t * (POW_P3 + t * (POW_P4 + t * POW_P5))));
    // V8 divides by (t1 - 2) - (w + z*w) here, where fdlibm subtracts after dividing.
    let r = (z * t1) / ((t1 - TWO) - (w + z * w));
    1.0 - (r - z)
}

/// `s * 2^(p_h + p_l)` for a product whose high word is `j`, scaled by the nearest integer power
/// of two and the fraction of `exp2_fraction`.
fn exp2_scaled(s: f64, p_h: f64, p_l: f64, j: i32) -> f64 {
    let (n, p_h) = nearest_integer(j, p_h);
    let z = exp2_fraction(p_h, p_l);
    let j = (high_word(z) as i32).wrapping_add(n.wrapping_shl(HIGH_EXP_SHIFT as u32));
    let z = if (j >> HIGH_EXP_SHIFT) <= 0 {
        scalbn(z, n)
    } else {
        with_high_word(z, j as u32)
    };
    s * z
}
