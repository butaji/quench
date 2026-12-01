// Platform-independent binary64 approximations used by the shared Math operations.
// See fdlibm.LICENSE for the retained Sun and V8 terms.
// Adapted from V8 src/base/ieee754.cc at V8 12.4.254.21 (Node 22).
// Copyright (C) 1993 by Sun Microsystems, Inc. All rights reserved.
// Developed at SunSoft, a Sun Microsystems, Inc. business.
// Permission to use, copy, modify, and distribute this software is freely
// granted, provided that this notice is preserved.
// Modified significantly by Google Inc.; Copyright 2016 the V8 project authors.

/// The sign bit of a binary64 value, which `fabs` clears.
const F64_SIGN_BIT: u64 = 0x8000_0000_0000_0000;
/// The sign bit of a high word, which `root` tests.
const WORD_SIGN: u32 = 0x8000_0000;

/// The high 32 bits of the binary64 representation of `x`.
fn high_word(x: f64) -> u32 {
    (x.to_bits() >> u32::BITS) as u32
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
    f64::from_bits((x.to_bits() & 0xffff_ffff_0000_0000) | u64::from(low))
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
    if n > 1023 {
        y *= SCALBN_UP;
        n -= 1023;
        if n > 1023 {
            y *= SCALBN_UP;
            n -= 1023;
            if n > 1023 {
                n = 1023;
            }
        }
    } else if n < -1022 {
        y *= SCALBN_DOWN;
        n += 1022 - 53;
        if n < -1022 {
            y *= SCALBN_DOWN;
            n += 1022 - 53;
            if n < -1022 {
                n = -1022;
            }
        }
    }
    y * f64::from_bits(((0x3ff + n) as u64) << 52)
}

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

/// `2^53`, which `pow` multiplies in to normalize a subnormal `x`.
const POW_TWO53: f64 = f64::from_bits(0x4340_0000_0000_0000);
/// `1e300`: squaring it overflows to infinity.
const POW_HUGE: f64 = f64::from_bits(0x7e37_e43c_8800_759c);
/// `1e-300`: squaring it underflows to zero.
const POW_TINY: f64 = f64::from_bits(0x01a5_6e1f_c2f8_f359);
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

/// The square root of a non-negative `x`, computed bit by bit as fdlibm's `__ieee754_sqrt`.
/// Its result is correctly rounded, like the hardware instruction. `+0` and `-0` give themselves,
/// `+Infinity` gives itself, and negative inputs give NaN.
fn root(x: f64) -> f64 {
    /// `1e-300`, added to or subtracted from `1` only to pick the rounding direction.
    const ROUNDING_TINY: f64 = f64::from_bits(0x01a5_6e1f_c2f8_f359);

    let mut ix0 = high_word(x);
    let mut ix1 = low_word(x);

    // Infinity and NaN: sqrt(+inf) = +inf, and NaN stays NaN.
    if (ix0 & 0x7ff0_0000) == 0x7ff0_0000 {
        return x * x + x;
    }
    // Zero and negative numbers.
    if (ix0 as i32) <= 0 {
        if ((ix0 & !WORD_SIGN) | ix1) == 0 {
            return x;
        } else if (ix0 as i32) < 0 {
            return (x - x) / (x - x);
        }
    }

    // Normalize x; a subnormal is scaled up until its exponent field is nonzero.
    let mut m: i32 = (ix0 >> 20) as i32;
    if m == 0 {
        while ix0 == 0 {
            m -= 21;
            ix0 |= ix1 >> 11;
            ix1 <<= 21;
        }
        let mut i: u32 = 0;
        while (ix0 & 0x0010_0000) == 0 {
            ix0 <<= 1;
            i += 1;
        }
        m -= i as i32 - 1;
        ix0 |= ix1 >> (32 - i);
        ix1 <<= i;
    }
    m -= 1023;
    ix0 = (ix0 & 0x000f_ffff) | 0x0010_0000;
    if (m & 1) != 0 {
        ix0 = ix0.wrapping_add(ix0).wrapping_add((ix1 & WORD_SIGN) >> 31);
        ix1 = ix1.wrapping_add(ix1);
    }
    m >>= 1;

    // Generate the root bit by bit: [q, q1] is the root, [s0, s1] its running square.
    ix0 = ix0.wrapping_add(ix0).wrapping_add((ix1 & WORD_SIGN) >> 31);
    ix1 = ix1.wrapping_add(ix1);
    let mut q: u32 = 0;
    let mut q1: u32 = 0;
    let mut s0: u32 = 0;
    let mut s1: u32 = 0;
    let mut r: u32 = 0x0020_0000;
    while r != 0 {
        let t = s0 + r;
        if t <= ix0 {
            s0 = t + r;
            ix0 -= t;
            q += r;
        }
        ix0 = ix0.wrapping_add(ix0).wrapping_add((ix1 & WORD_SIGN) >> 31);
        ix1 = ix1.wrapping_add(ix1);
        r >>= 1;
    }
    r = WORD_SIGN;
    while r != 0 {
        let t1 = s1.wrapping_add(r);
        let t = s0;
        if t < ix0 || (t == ix0 && t1 <= ix1) {
            s1 = t1.wrapping_add(r);
            if (t1 & WORD_SIGN) == WORD_SIGN && (s1 & WORD_SIGN) == 0 {
                s0 += 1;
            }
            ix0 = ix0.wrapping_sub(t);
            if ix1 < t1 {
                ix0 = ix0.wrapping_sub(1);
            }
            ix1 = ix1.wrapping_sub(t1);
            q1 = q1.wrapping_add(r);
        }
        ix0 = ix0.wrapping_add(ix0).wrapping_add((ix1 & WORD_SIGN) >> 31);
        ix1 = ix1.wrapping_add(ix1);
        r >>= 1;
    }

    // A nonzero remainder means the root is inexact; a floating add picks the rounding direction.
    if (ix0 | ix1) != 0 {
        let one = 1.0_f64;
        let mut z = one - ROUNDING_TINY;
        if z >= one {
            z = one + ROUNDING_TINY;
            if q1 == 0xffff_ffff {
                q1 = 0;
                q += 1;
            } else if z > one {
                if q1 == 0xffff_fffe {
                    q += 1;
                }
                q1 = q1.wrapping_add(2);
            } else {
                q1 = q1.wrapping_add(q1 & 1);
            }
        }
    }

    let mut hi = (q >> 1).wrapping_add(0x3fe0_0000);
    let mut lo = q1 >> 1;
    if (q & 1) == 1 {
        lo |= WORD_SIGN;
    }
    hi = hi.wrapping_add((m << 20) as u32);
    f64::from_bits((u64::from(hi) << u32::BITS) | u64::from(lo))
}

/// `Math.log`: the natural logarithm of `x`, as V8 12.4's `base::ieee754::log`. Negative `x` gives NaN,
/// `+-0` gives `-Infinity`, `+Infinity` is returned as is, and NaN is returned unchanged.
pub(crate) fn log(x: f64) -> f64 {
    const TWO54: f64 = f64::from_bits(0x4350_0000_0000_0000);
    let mut x = x;
    let mut hx = high_word(x) as i32;
    let lx = low_word(x);
    let mut k: i32 = 0;

    if hx < 0x0010_0000 {
        if (((hx & 0x7fff_ffff) as u32) | lx) == 0 {
            return f64::NEG_INFINITY;
        }
        if hx < 0 {
            return f64::NAN;
        }
        k -= 54;
        x *= TWO54;
        hx = high_word(x) as i32;
    }
    if hx >= 0x7ff0_0000 {
        return x + x;
    }
    k += (hx >> 20) - 1023;
    hx &= 0x000f_ffff;
    let mut i = (hx + 0x95F64) & 0x0010_0000;
    x = with_high_word(x, (hx | (i ^ 0x3ff0_0000)) as u32);
    k += i >> 20;
    let f = x - 1.0;
    if (0x000f_ffff & (2 + hx)) < 3 {
        if f == 0.0 {
            if k == 0 {
                return 0.0;
            }
            let dk = k as f64;
            return dk * LOG_LN2_HI + dk * LOG_LN2_LO;
        }
        let r = f * f * (0.5 - 0.33333333333333333 * f);
        if k == 0 {
            return f - r;
        }
        let dk = k as f64;
        return dk * LOG_LN2_HI - ((r - dk * LOG_LN2_LO) - f);
    }
    let s = f / (2.0 + f);
    let dk = k as f64;
    let z = s * s;
    i = hx - 0x6147A;
    let w = z * z;
    let j = 0x6B851 - hx;
    let t1 = w * (LOG_LG2 + w * (LOG_LG4 + w * LOG_LG6));
    let t2 = z * (LOG_LG1 + w * (LOG_LG3 + w * (LOG_LG5 + w * LOG_LG7)));
    i |= j;
    let r = t2 + t1;
    if i > 0 {
        let hfsq = 0.5 * f * f;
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

/// `Math.pow`: `x` raised to the power `y`, as V8 12.4's `base::ieee754::pow`, which is fdlibm's
/// algorithm with V8's changes. It already returns JavaScript's results for NaN exponents and for
/// `(+-1) ** +-Infinity` (NaN), so `power` is this same function.
pub(crate) fn pow(x: f64, y: f64) -> f64 {
    let hx = high_word(x) as i32;
    let lx = low_word(x);
    let hy = high_word(y) as i32;
    let ly = low_word(y);
    let mut ix: i32 = hx & 0x7fff_ffff;
    let iy: i32 = hy & 0x7fff_ffff;

    // y == 0: x**0 = 1, even if x is NaN.
    if ((iy as u32) | ly) == 0 {
        return 1.0;
    }
    // NaN if either argument is NaN, so 1 ** NaN is NaN here.
    if ix > 0x7ff0_0000
        || (ix == 0x7ff0_0000 && lx != 0)
        || iy > 0x7ff0_0000
        || (iy == 0x7ff0_0000 && ly != 0)
    {
        return x + y;
    }

    // yisint: 0 if y is not an integer, 1 if it is an odd integer, 2 if it is an even integer.
    let mut yisint: i32 = 0;
    if hx < 0 {
        if iy >= 0x4340_0000 {
            yisint = 2;
        } else if iy >= 0x3ff0_0000 {
            let k = (iy >> 20) - 0x3ff;
            if k > 20 {
                let j = (ly >> (52 - k)) as i32;
                if (j << (52 - k)) == (ly as i32) {
                    yisint = 2 - (j & 1);
                }
            } else if ly == 0 {
                let j = iy >> (20 - k);
                if (j << (20 - k)) == iy {
                    yisint = 2 - (j & 1);
                }
            }
        }
    }

    if ly == 0 {
        // y is +-inf: (+-1) ** +-inf is NaN, otherwise |x| > 1 gives inf or 0, and |x| < 1 the reverse.
        if iy == 0x7ff0_0000 {
            return if ((ix - 0x3ff0_0000) | (lx as i32)) == 0 {
                y - y
            } else if ix >= 0x3ff0_0000 {
                if hy >= 0 {
                    y
                } else {
                    0.0
                }
            } else if hy < 0 {
                -y
            } else {
                0.0
            };
        }
        // y is +-1.
        if iy == 0x3ff0_0000 {
            return if hy < 0 { 1.0 / x } else { x };
        }
        // y is 2.
        if hy == 0x4000_0000 {
            return x * x;
        }
        // y is 0.5 and x is non-negative.
        if hy == 0x3fe0_0000 && hx >= 0 {
            return root(x);
        }
    }

    let mut ax: f64 = fabs(x);
    if lx == 0 && (ix == 0x7ff0_0000 || ix == 0 || ix == 0x3ff0_0000) {
        // x is +-0, +-inf, or +-1.
        let mut z: f64 = ax;
        if hy < 0 {
            z = 1.0 / z;
        }
        if hx < 0 {
            if ((ix - 0x3ff0_0000) | yisint) == 0 {
                // (-1) raised to a non-integer is NaN.
                z = f64::NAN;
            } else if yisint == 1 {
                // (x < 0) raised to an odd integer.
                z = -z;
            }
        }
        return z;
    }

    // n is 1 for x >= 0 and 0 for x < 0.
    let n0 = (hx >> 31) + 1;
    if (n0 | yisint) == 0 {
        // (x < 0) raised to a non-integer is NaN.
        return f64::NAN;
    }
    let mut s: f64 = 1.0;
    if (n0 | (yisint - 1)) == 0 {
        // (x < 0) raised to an odd integer.
        s = -1.0;
    }

    let t1: f64;
    let t2: f64;
    // |y| is huge.
    if iy > 0x41e0_0000 {
        // |y| > 2^64 must overflow or underflow.
        if iy > 0x43f0_0000 {
            if ix <= 0x3fef_ffff {
                return if hy < 0 {
                    POW_HUGE * POW_HUGE
                } else {
                    POW_TINY * POW_TINY
                };
            }
            if ix >= 0x3ff0_0000 {
                return if hy > 0 {
                    POW_HUGE * POW_HUGE
                } else {
                    POW_TINY * POW_TINY
                };
            }
        }
        // Over- or underflow unless x is close to one.
        if ix < 0x3fef_ffff {
            return if hy < 0 {
                s * POW_HUGE * POW_HUGE
            } else {
                s * POW_TINY * POW_TINY
            };
        }
        if ix > 0x3ff0_0000 {
            return if hy > 0 {
                s * POW_HUGE * POW_HUGE
            } else {
                s * POW_TINY * POW_TINY
            };
        }
        // |1 - x| is tiny, so log(x) is x - x^2/2 + x^3/3 - x^4/4.
        let t = ax - 1.0;
        let w = (t * t) * (0.5 - t * (0.3333333333333333333333 - t * 0.25));
        let u = POW_IVLN2_H * t;
        let v = t * POW_IVLN2_L - w * POW_IVLN2;
        t1 = with_low_word(u + v, 0);
        t2 = v - (t1 - u);
    } else {
        let mut n: i32 = 0;
        // Normalize a subnormal |x|.
        if ix < 0x0010_0000 {
            ax *= POW_TWO53;
            n -= 53;
            ix = high_word(ax) as i32;
        }
        n += (ix >> 20) - 0x3ff;
        let j = ix & 0x000f_ffff;
        // Choose the interval for |x|'s significand.
        ix = j | 0x3ff0_0000;
        let k: i32;
        if j <= 0x3988E {
            k = 0;
        } else if j < 0xBB67A {
            k = 1;
        } else {
            k = 0;
            n += 1;
            ix -= 0x0010_0000;
        }
        let ki = k as usize;
        ax = with_high_word(ax, ix as u32);

        // ss = s_h + s_l = (x - 1)/(x + 1) or (x - 1.5)/(x + 1.5).
        let u = ax - POW_BP[ki];
        let v = 1.0 / (ax + POW_BP[ki]);
        let ss = u * v;
        let s_h = with_low_word(ss, 0);

        // t_h = ax + bp[k], high part; t_l is the tail.
        let t_h = with_high_word(
            0.0,
            (((ix as u32) >> 1) | 0x2000_0000) + 0x0008_0000 + ((k as u32) << 18),
        );
        let t_l = ax - (t_h - POW_BP[ki]);
        let s_l = v * ((u - s_h * t_h) - s_h * t_l);

        // log(ax).
        let s2 = ss * ss;
        let mut r = s2
            * s2
            * (POW_L1
                + s2 * (POW_L2 + s2 * (POW_L3 + s2 * (POW_L4 + s2 * (POW_L5 + s2 * POW_L6)))));
        r += s_l * (s_h + ss);
        let s2 = s_h * s_h;
        let t_h = with_low_word(3.0 + s2 + r, 0);
        let t_l = r - ((t_h - 3.0) - s2);

        // u + v = ss * (1 + ...).
        let u = s_h * t_h;
        let v = s_l * t_h + t_l * ss;

        // 2/(3 log2) * (ss + ...).
        let p_h = with_low_word(u + v, 0);
        let p_l = v - (p_h - u);
        let z_h = POW_CP_H * p_h;
        let z_l = POW_CP_L * p_h + p_l * POW_CP + POW_DP_L[ki];

        // log2(ax) = n + dp_h + z_h + z_l.
        let t = n as f64;
        t1 = with_low_word(((z_h + z_l) + POW_DP_H[ki]) + t, 0);
        t2 = z_l - (((t1 - t) - POW_DP_H[ki]) - z_h);
    }

    // Split y into y1 + y2 and compute (y1 + y2) * (t1 + t2).
    let y1 = with_low_word(y, 0);
    let p_l = (y - y1) * t1 + y * t2;
    let mut p_h = y1 * t1;
    let z = p_l + p_h;
    let mut j = (z.to_bits() >> 32) as i32;
    let i = z.to_bits() as i32;

    if j >= 0x4090_0000 {
        // z >= 1024.
        if ((j - 0x4090_0000) | i) != 0 {
            return s * POW_HUGE * POW_HUGE;
        }
        if p_l + POW_OVT > z - p_h {
            return s * POW_HUGE * POW_HUGE;
        }
    } else if (j & 0x7fff_ffff) >= 0x4090_cc00 {
        // z <= -1075.
        if ((j as u32).wrapping_sub(0xc090_cc00) | (i as u32)) != 0 {
            return s * POW_TINY * POW_TINY;
        }
        if p_l <= z - p_h {
            return s * POW_TINY * POW_TINY;
        }
    }

    // Compute 2^(p_h + p_l).
    let i = j & 0x7fff_ffff;
    let mut k = (i >> 20) - 0x3ff;
    let mut n: i32 = 0;
    if i > 0x3fe0_0000 {
        // |z| > 0.5: set n = [z + 0.5].
        n = j + (0x0010_0000 >> (k + 1));
        k = ((n & 0x7fff_ffff) >> 20) - 0x3ff;
        let t = with_high_word(0.0, (n & !(0x000f_ffff >> k)) as u32);
        n = ((n & 0x000f_ffff) | 0x0010_0000) >> (20 - k);
        if j < 0 {
            n = -n;
        }
        p_h -= t;
    }

    let t = with_low_word(p_l + p_h, 0);
    let u = t * POW_LG2_H;
    let v = (p_l - (t - p_h)) * POW_LG2 + t * POW_LG2_L;
    let mut z = u + v;
    let w = v - (z - u);
    let t = z * z;
    let t1_poly = z - t * (POW_P1 + t * (POW_P2 + t * (POW_P3 + t * (POW_P4 + t * POW_P5))));
    // V8 divides by (t1 - 2) - (w + z*w) here, where fdlibm subtracts after dividing.
    let r = (z * t1_poly) / ((t1_poly - 2.0) - (w + z * w));
    z = 1.0 - (r - z);
    j = high_word(z) as i32;
    j = j.wrapping_add(n.wrapping_shl(20));

    if (j >> 20) <= 0 {
        // Subnormal output.
        z = scalbn(z, n);
    } else {
        z = with_high_word(z, j as u32);
    }
    s * z
}

/// `Number::exponentiate` (JavaScript `**` and `Math.pow`). NaN exponents, `(+-1) ** +-Infinity`,
/// and the other JavaScript edge cases are handled by `pow`, which follows V8's special cases.
pub(crate) fn power(base: f64, exponent: f64) -> f64 {
    pow(base, exponent)
}
