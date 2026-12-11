//! `Math.log`: fdlibm's natural logarithm with V8's changes, as its input reduction, tiny-`f`
//! case and series.

use super::*;

/// The high part of `ln 2`, split so that `ln 2 = LOG_LN2_HI + LOG_LN2_LO` and `n * LOG_LN2_HI` is
/// exact for `|n| < 2000`.
const LOG_LN2_HI: f64 = f64::from_bits(0x3fe6_2e42_fee0_0000);
/// The low part of `ln 2`, so that `LOG_LN2_HI + LOG_LN2_LO` is `ln 2` to extra precision.
const LOG_LN2_LO: f64 = f64::from_bits(0x3dea_39ef_3579_3c76);
/// The first coefficient of `R(z)`, the `log` polynomial in `s^2`.
const LOG_LG1: f64 = f64::from_bits(0x3fe5_5555_5555_5593);
/// The second coefficient of `R(z)`, the `log` polynomial in `s^2`.
const LOG_LG2: f64 = f64::from_bits(0x3fd9_9999_9997_fa04);
/// The third coefficient of `R(z)`, the `log` polynomial in `s^2`.
const LOG_LG3: f64 = f64::from_bits(0x3fd2_4924_9422_9359);
/// The fourth coefficient of `R(z)`, the `log` polynomial in `s^2`.
const LOG_LG4: f64 = f64::from_bits(0x3fcc_71c5_1d8e_78af);
/// The fifth coefficient of `R(z)`, the `log` polynomial in `s^2`.
const LOG_LG5: f64 = f64::from_bits(0x3fc7_4664_96cb_03de);
/// The sixth coefficient of `R(z)`, the `log` polynomial in `s^2`.
const LOG_LG6: f64 = f64::from_bits(0x3fc3_9a09_d078_c69f);
/// The seventh coefficient of `R(z)`, the `log` polynomial in `s^2`.
const LOG_LG7: f64 = f64::from_bits(0x3fc2_f112_df3e_5244);
/// The power of two that scales a subnormal `x` into the normal range: `2^54`.
const LOG_SUBNORMAL_SHIFT: i32 = 54;
/// The offset that moves `x`'s significand across `sqrt(2)`, which the reduction splits on.
const LOG_SQRT2_OFFSET: i32 = 0x95F64;
/// The lower high-word bound of the series' correction term.
const LOG_SPLIT_LOW: i32 = 0x6147A;
/// The upper high-word bound of the series' correction term.
const LOG_SPLIT_HIGH: i32 = 0x6B851;
/// `1/3` as fdlibm's `log` writes it in the tiny-`f` case.
const LOG_TAYLOR_THIRD: f64 = 0.333_333_333_333_333_3;
/// The offset added to `f`'s high word before the tiny-`f` test.
const LOG_TINY_OFFSET: i32 = 2;
/// The bound below which the offset mantissa marks `f` as tiny.
const LOG_TINY_LIMIT: i32 = 3;

/// `Math.log`: the natural logarithm of `x`, as V8 12.4's `base::ieee754::log`. Negative `x` gives NaN,
/// `+-0` gives `-Infinity`, `+Infinity` is returned as is, and NaN is returned unchanged.
pub(crate) fn log(x: f64) -> f64 {
    let (x, k) = match reduce_input(x) {
        Ok(reduced) => reduced,
        Err(result) => return result,
    };
    let hx = high_word(x) as i32;
    let k = k + ((hx >> HIGH_EXP_SHIFT) - EXP_BIAS);
    let hx = hx & HIGH_MANTISSA_MASK;
    let i = (hx + LOG_SQRT2_OFFSET) & HIDDEN_BIT;
    let x = with_high_word(x, (hx | (i ^ ONE_HIGH)) as u32);
    let k = k + (i >> HIGH_EXP_SHIFT);
    let f = x - 1.0;
    if (HIGH_MANTISSA_MASK & (LOG_TINY_OFFSET + hx)) < LOG_TINY_LIMIT {
        return log_tiny(f, k);
    }
    log_series(f, k, hx)
}

/// `x` scaled into the normal range, with the power of two `k` it was scaled by; or the result
/// for a zero, negative or non-finite `x`.
fn reduce_input(x: f64) -> Result<(f64, i32), f64> {
    const TWO54: f64 = f64::from_bits(0x4350_0000_0000_0000);
    let hx = high_word(x) as i32;
    let (x, k) = if hx < HIDDEN_BIT {
        if (((hx & HIGH_ABS_MASK) as u32) | low_word(x)) == 0 {
            return Err(f64::NEG_INFINITY);
        }
        if hx < 0 {
            return Err(f64::NAN);
        }
        (x * TWO54, -LOG_SUBNORMAL_SHIFT)
    } else {
        (x, 0)
    };
    if high_word(x) as i32 >= INF_HIGH {
        return Err(x + x);
    }
    Ok((x, k))
}

/// `log(1 + f)` for an `f` so small that the first two terms of the series are exact.
fn log_tiny(f: f64, k: i32) -> f64 {
    if f == 0.0 {
        if k == 0 {
            return 0.0;
        }
        let dk = k as f64;
        return dk * LOG_LN2_HI + dk * LOG_LN2_LO;
    }
    let r = f * f * (ONE_HALF - LOG_TAYLOR_THIRD * f);
    if k == 0 {
        return f - r;
    }
    let dk = k as f64;
    dk * LOG_LN2_HI - ((r - dk * LOG_LN2_LO) - f)
}

/// `log(1 + f)` by fdlibm's `R(z)` series in `s^2`, with the high word `hx` choosing its
/// correction term.
fn log_series(f: f64, k: i32, hx: i32) -> f64 {
    let s = f / (TWO + f);
    let dk = k as f64;
    let z = s * s;
    let i = (hx - LOG_SPLIT_LOW) | (LOG_SPLIT_HIGH - hx);
    let w = z * z;
    let t1 = w * (LOG_LG2 + w * (LOG_LG4 + w * LOG_LG6));
    let t2 = z * (LOG_LG1 + w * (LOG_LG3 + w * (LOG_LG5 + w * LOG_LG7)));
    let r = t2 + t1;
    if i > 0 {
        let hfsq = ONE_HALF * f * f;
        if k == 0 {
            f - (hfsq - s * (hfsq + r))
        } else {
            dk * LOG_LN2_HI - ((hfsq - (s * (hfsq + r) + dk * LOG_LN2_LO)) - f)
        }
    } else if k == 0 {
        f - s * (f - r)
    } else {
        dk * LOG_LN2_HI - ((s * (f - r) - dk * LOG_LN2_LO) - f)
    }
}
