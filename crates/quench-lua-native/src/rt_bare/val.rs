//! Dynamic arithmetic, bitwise, comparison, and length operations on NaN-boxed Lua values.

use crate::abi::*;
use crate::stdlib::raise_msg;
use crate::string::{box_int_or_float, parse_lua_number, str_bytes};

const SHIFT_BITS_MAX: i64 = 64;

#[derive(Clone, Copy)]
pub enum Num {
    Int(i64),
    Float(f64),
}

impl Num {
    #[inline]
    pub fn as_f64(self) -> f64 {
        match self {
            Self::Int(i) => i as f64,
            Self::Float(f) => f,
        }
    }
}

#[inline]
pub fn extract_num(v: u64) -> Option<Num> {
    if tag_of(v) == TAG_INT {
        return Some(Num::Int(unbox_i48(v)));
    }
    if is_float(v) {
        return Some(Num::Float(f64::from_bits(v)));
    }
    if tag_of(v) == TAG_STR {
        let (p, len) = unsafe { str_bytes(v) };
        let parsed = unsafe { parse_lua_number(p, len, None) };
        if parsed != VAL_NIL {
            return extract_num(parsed);
        }
    }
    None
}

#[inline]
pub fn req_num(v: u64) -> Num {
    match extract_num(v) {
        Some(n) => n,
        None => unsafe { raise_msg(b"attempt to perform arithmetic on a non-number value") },
    }
}

#[inline]
pub fn to_i64_checked(v: u64) -> i64 {
    match extract_num(v) {
        Some(Num::Int(i)) => i,
        Some(Num::Float(f)) => {
            let i = f as i64;
            if (i as f64) == f {
                return i;
            }
            unsafe { raise_msg(b"number has no integer representation") }
        }
        None => unsafe { raise_msg(b"number expected") },
    }
}

#[inline]
pub fn to_f64_checked(v: u64) -> f64 {
    req_num(v).as_f64()
}

#[inline]
pub fn floor_f64(x: f64) -> f64 {
    const TWO_52: f64 = 4_503_599_627_370_496.0;
    if x != x || x >= TWO_52 || x <= -TWO_52 {
        return x;
    }
    let t = (x as i64) as f64;
    if t > x { t - 1.0 } else { t }
}

#[unsafe(no_mangle)]
pub extern "C" fn rt_add(a: u64, b: u64) -> u64 {
    match (req_num(a), req_num(b)) {
        (Num::Int(x), Num::Int(y)) => box_int_or_float(x.wrapping_add(y)),
        (x, y) => (x.as_f64() + y.as_f64()).to_bits(),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn rt_sub(a: u64, b: u64) -> u64 {
    match (req_num(a), req_num(b)) {
        (Num::Int(x), Num::Int(y)) => box_int_or_float(x.wrapping_sub(y)),
        (x, y) => (x.as_f64() - y.as_f64()).to_bits(),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn rt_mul(a: u64, b: u64) -> u64 {
    match (req_num(a), req_num(b)) {
        (Num::Int(x), Num::Int(y)) => box_int_or_float(x.wrapping_mul(y)),
        (x, y) => (x.as_f64() * y.as_f64()).to_bits(),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn rt_div(a: u64, b: u64) -> u64 {
    (req_num(a).as_f64() / req_num(b).as_f64()).to_bits()
}

#[unsafe(no_mangle)]
pub extern "C" fn rt_idiv(a: u64, b: u64) -> u64 {
    match (req_num(a), req_num(b)) {
        (Num::Int(x), Num::Int(y)) => {
            if y == 0 {
                unsafe { raise_msg(b"attempt to divide by zero") };
            }
            let mut q = x.wrapping_div(y);
            let r = x.wrapping_rem(y);
            if r != 0 && (r ^ y) < 0 {
                q = q.wrapping_sub(1);
            }
            box_int_or_float(q)
        }
        (x, y) => floor_f64(x.as_f64() / y.as_f64()).to_bits(),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn rt_mod(a: u64, b: u64) -> u64 {
    match (req_num(a), req_num(b)) {
        (Num::Int(x), Num::Int(y)) => {
            if y == 0 {
                unsafe { raise_msg(b"attempt to perform 'n%0'") };
            }
            let mut r = x.wrapping_rem(y);
            if r != 0 && (r ^ y) < 0 {
                r = r.wrapping_add(y);
            }
            box_int_or_float(r)
        }
        (x, y) => {
            let fx = x.as_f64();
            let fy = y.as_f64();
            (fx - floor_f64(fx / fy) * fy).to_bits()
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn rt_neg(a: u64) -> u64 {
    match req_num(a) {
        Num::Int(x) => box_int_or_float(x.wrapping_neg()),
        Num::Float(f) => (-f).to_bits(),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn rt_pow(a: u64, b: u64) -> u64 {
    let base = req_num(a).as_f64();
    let exp = req_num(b);
    match exp {
        Num::Int(e) => pow_int_f64(base, e).to_bits(),
        Num::Float(ef) => {
            let ei = ef as i64;
            if (ei as f64) == ef {
                return pow_int_f64(base, ei).to_bits();
            }
            crate::stdlib::math_pow_f64(base, ef).to_bits()
        }
    }
}

fn pow_int_f64(mut base: f64, exp: i64) -> f64 {
    let neg = exp < 0;
    let mut e = if neg { exp.wrapping_neg() as u64 } else { exp as u64 };
    let mut res = 1.0_f64;
    while e > 0 {
        if (e & 1) != 0 {
            res *= base;
        }
        e >>= 1;
        if e > 0 {
            base *= base;
        }
    }
    if neg { 1.0 / res } else { res }
}

#[unsafe(no_mangle)]
pub extern "C" fn rt_band(a: u64, b: u64) -> u64 {
    box_int_or_float(to_i64_checked(a) & to_i64_checked(b))
}

#[unsafe(no_mangle)]
pub extern "C" fn rt_bor(a: u64, b: u64) -> u64 {
    box_int_or_float(to_i64_checked(a) | to_i64_checked(b))
}

#[unsafe(no_mangle)]
pub extern "C" fn rt_bxor(a: u64, b: u64) -> u64 {
    box_int_or_float(to_i64_checked(a) ^ to_i64_checked(b))
}

#[unsafe(no_mangle)]
pub extern "C" fn rt_bnot(a: u64) -> u64 {
    box_int_or_float(!to_i64_checked(a))
}

#[unsafe(no_mangle)]
pub extern "C" fn rt_shl(a: u64, b: u64) -> u64 {
    let x = to_i64_checked(a) as u64;
    let s = to_i64_checked(b);
    let out = if s >= SHIFT_BITS_MAX || s <= -SHIFT_BITS_MAX {
        0
    } else if s >= 0 {
        x << (s as u32)
    } else {
        x >> ((-s) as u32)
    };
    box_int_or_float(out as i64)
}

#[unsafe(no_mangle)]
pub extern "C" fn rt_shr(a: u64, b: u64) -> u64 {
    let x = to_i64_checked(a) as u64;
    let s = to_i64_checked(b);
    let out = if s >= SHIFT_BITS_MAX || s <= -SHIFT_BITS_MAX {
        0
    } else if s >= 0 {
        x >> (s as u32)
    } else {
        x << ((-s) as u32)
    };
    box_int_or_float(out as i64)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn rt_val_eq(a: u64, b: u64) -> bool {
    if a == b {
        return !(is_float(a) && f64::from_bits(a) != f64::from_bits(a));
    }
    let ta = tag_of(a);
    let tb = tag_of(b);
    if ta == TAG_STR && tb == TAG_STR {
        return unsafe { crate::string::rt_str_eq(a, b) };
    }
    if ta == TAG_INT && is_float(b) {
        return (unbox_i48(a) as f64) == f64::from_bits(b);
    }
    if is_float(a) && tb == TAG_INT {
        return f64::from_bits(a) == (unbox_i48(b) as f64);
    }
    is_float(a) && is_float(b) && f64::from_bits(a) == f64::from_bits(b)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn rt_val_lt(a: u64, b: u64) -> bool {
    if tag_of(a) == TAG_INT && tag_of(b) == TAG_INT {
        return unbox_i48(a) < unbox_i48(b);
    }
    if tag_of(a) == TAG_STR && tag_of(b) == TAG_STR {
        return unsafe { crate::string::rt_str_cmp(a, b) < 0 };
    }
    if (tag_of(a) == TAG_INT || is_float(a)) && (tag_of(b) == TAG_INT || is_float(b)) {
        return to_f64_checked(a) < to_f64_checked(b);
    }
    unsafe { raise_msg(b"attempt to compare incompatible values") }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn rt_val_le(a: u64, b: u64) -> bool {
    if tag_of(a) == TAG_INT && tag_of(b) == TAG_INT {
        return unbox_i48(a) <= unbox_i48(b);
    }
    if tag_of(a) == TAG_STR && tag_of(b) == TAG_STR {
        return unsafe { crate::string::rt_str_cmp(a, b) <= 0 };
    }
    if (tag_of(a) == TAG_INT || is_float(a)) && (tag_of(b) == TAG_INT || is_float(b)) {
        return to_f64_checked(a) <= to_f64_checked(b);
    }
    unsafe { raise_msg(b"attempt to compare incompatible values") }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn rt_len(v: u64) -> u64 {
    match tag_of(v) {
        TAG_STR => {
            let (_, len) = unsafe { str_bytes(v) };
            box_int_or_float(len as i64)
        }
        TAG_ARR => box_int_or_float(unsafe { crate::packed::rt_arr_len(v) }),
        TAG_TBL => box_int_or_float(unsafe { crate::table::rt_tbl_len(v) }),
        TAG_OBJ => box_i48(0),
        _ => unsafe { raise_msg(b"attempt to get length of invalid value") },
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn rt_to_f64(v: u64) -> f64 {
    to_f64_checked(v)
}
