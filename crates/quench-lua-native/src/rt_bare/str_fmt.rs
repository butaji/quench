//! String/number parsing, formatting (`tostring`, `string.format`), and numeric boxing.

use crate::abi::*;
use crate::gc;
use crate::string::{alloc_str_bytes, str_bytes};
use crate::sys;

const DEC_BUF_CAP: usize = 32;
const FLOAT_BUF_CAP: usize = 64;
const DECIMAL_BASE: i64 = 10;
const HEX_BASE: u32 = 16;
const RADIX_MIN: i64 = 2;
const RADIX_MAX: i64 = 36;
const DIGIT_ZERO: u8 = b'0';
const DIGIT_A: u8 = b'a';
const SIGN_BIT_U64: u64 = 1_u64 << 63;
const DEFAULT_FLOAT_PREC: usize = 9;
const MAX_FORMAT_PREC: usize = 18;
const G_FORMAT_PREC: usize = 14;
const ROUND_HALF: f64 = 0.5;
const LARGE_FLOAT_LIMIT: f64 = 1e14;
const TINY_FLOAT_LIMIT: f64 = 1e-4;

#[inline]
pub fn box_int_or_float(n: i64) -> u64 {
    if fits_i48(n) { box_i48(n) } else { (n as f64).to_bits() }
}

pub unsafe fn write_i64_buf(mut n: i64, buf: *mut u8) -> usize {
    let mut tmp = [0_u8; DEC_BUF_CAP];
    let neg = n < 0;
    let mut u = if neg { n.wrapping_neg() as u64 } else { n as u64 };
    let mut len = 0;
    if u == 0 {
        unsafe { *tmp.as_mut_ptr() = DIGIT_ZERO };
        len = 1;
    }
    while u > 0 {
        unsafe { *tmp.as_mut_ptr().add(len) = DIGIT_ZERO + (u % DECIMAL_BASE as u64) as u8 };
        len += 1;
        u /= DECIMAL_BASE as u64;
        let _ = &mut n;
    }
    let mut out_len = 0;
    if neg {
        unsafe { *buf = b'-' };
        out_len = 1;
    }
    let mut i = len;
    while i > 0 {
        i -= 1;
        unsafe { *buf.add(out_len) = *tmp.as_ptr().add(i) };
        out_len += 1;
    }
    out_len
}

pub unsafe fn write_lua_float(mut x: f64, buf: *mut u8) -> usize {
    if x != x {
        unsafe { sys::memcpy(buf.cast(), b"nan".as_ptr().cast(), b"nan".len()) };
        return b"nan".len();
    }
    let mut pos = 0;
    if (x.to_bits() & SIGN_BIT_U64) != 0 {
        unsafe { *buf = b'-' };
        pos = 1;
        x = f64::from_bits(x.to_bits() & !SIGN_BIT_U64);
    }
    if x == f64::INFINITY {
        unsafe { sys::memcpy(buf.add(pos).cast(), b"inf".as_ptr().cast(), b"inf".len()) };
        return pos + b"inf".len();
    }
    pos + unsafe { write_fixed_trimmed(x, G_FORMAT_PREC, buf.add(pos), true) }
}

unsafe fn write_fixed_trimmed(x: f64, prec: usize, buf: *mut u8, add_dot_zero: bool) -> usize {
    if x >= LARGE_FLOAT_LIMIT || (x > 0.0 && x < TINY_FLOAT_LIMIT) {
        return unsafe { write_sci(x, prec, buf) };
    }
    let int_part = x as u64;
    let frac = x - (int_part as f64);
    let mut scale = 1.0_f64;
    let mut p = 0;
    while p < prec {
        scale *= DECIMAL_BASE as f64;
        p += 1;
    }
    let rounded = (frac * scale + ROUND_HALF) as u64;
    let (ip, fp) = if (rounded as f64) >= scale { (int_part + 1, 0) } else { (int_part, rounded) };
    let len = unsafe { write_u64_dec(ip, buf) };
    if fp == 0 {
        return append_zero_dot(buf, len, add_dot_zero);
    }
    len + unsafe { write_frac_digits(buf.add(len), scale as u64, fp, add_dot_zero) }
}

fn append_zero_dot(buf: *mut u8, mut len: usize, add_dot_zero: bool) -> usize {
    if add_dot_zero {
        unsafe {
            *buf.add(len) = b'.';
            *buf.add(len + 1) = DIGIT_ZERO;
        }
        len += b".0".len();
    }
    len
}

unsafe fn write_frac_digits(buf: *mut u8, scale: u64, mut rem: u64, trim: bool) -> usize {
    unsafe { *buf = b'.' };
    let mut div = scale / DECIMAL_BASE as u64;
    let mut frac_len = 0;
    while div > 0 {
        unsafe { *buf.add(1 + frac_len) = DIGIT_ZERO + (rem / div) as u8 };
        rem %= div;
        div /= DECIMAL_BASE as u64;
        frac_len += 1;
    }
    if trim {
        while frac_len > 1 && unsafe { *buf.add(frac_len) } == DIGIT_ZERO {
            frac_len -= 1;
        }
    }
    1 + frac_len
}

unsafe fn write_u64_dec(mut u: u64, buf: *mut u8) -> usize {
    let mut tmp = [0_u8; DEC_BUF_CAP];
    let mut len = 0;
    if u == 0 {
        unsafe { *buf = DIGIT_ZERO };
        return 1;
    }
    while u > 0 {
        unsafe { *tmp.as_mut_ptr().add(len) = DIGIT_ZERO + (u % DECIMAL_BASE as u64) as u8 };
        len += 1;
        u /= DECIMAL_BASE as u64;
    }
    let mut out = 0;
    while out < len {
        unsafe { *buf.add(out) = *tmp.as_ptr().add(len - 1 - out) };
        out += 1;
    }
    len
}

unsafe fn write_sci(mut x: f64, prec: usize, buf: *mut u8) -> usize {
    if x == 0.0 {
        unsafe { *buf = DIGIT_ZERO };
        return 1;
    }
    let mut exp: i64 = 0;
    while x >= DECIMAL_BASE as f64 {
        x /= DECIMAL_BASE as f64;
        exp += 1;
    }
    while x < 1.0 {
        x *= DECIMAL_BASE as f64;
        exp -= 1;
    }
    let mut len = unsafe { write_fixed_trimmed(x, prec, buf, false) };
    unsafe { *buf.add(len) = b'e' };
    len += 1;
    if exp >= 0 {
        unsafe { *buf.add(len) = b'+' };
        len += 1;
    }
    len + unsafe { write_i64_buf(exp, buf.add(len)) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn rt_tostring(v: u64) -> u64 {
    let mut buf = [0_u8; FLOAT_BUF_CAP];
    let ptr = buf.as_mut_ptr();
    match tag_of(v) {
        TAG_STR => v,
        TAG_NIL_BOOL => static_str_for_bool(v),
        TAG_INT => {
            let len = unsafe { write_i64_buf(unbox_i48(v), ptr) };
            unsafe { alloc_str_bytes(ptr, len) }
        }
        _ if is_float(v) => {
            let len = unsafe { write_lua_float(f64::from_bits(v), ptr) };
            unsafe { alloc_str_bytes(ptr, len) }
        }
        _ => unsafe { format_tagged_ptr(v, ptr) },
    }
}

fn static_str_for_bool(v: u64) -> u64 {
    if v == VAL_NIL {
        unsafe { alloc_str_bytes(b"nil".as_ptr(), b"nil".len()) }
    } else if v == VAL_FALSE {
        unsafe { alloc_str_bytes(b"false".as_ptr(), b"false".len()) }
    } else {
        unsafe { alloc_str_bytes(b"true".as_ptr(), b"true".len()) }
    }
}

unsafe fn format_tagged_ptr(v: u64, buf: *mut u8) -> u64 {
    let label: &[u8] = if tag_of(v) == TAG_FN { b"function: 0x" } else { b"table: 0x" };
    unsafe { sys::memcpy(buf.cast(), label.as_ptr().cast(), label.len()) };
    let mut addr = v & PAYLOAD_MASK;
    let mut tmp = [0_u8; HEX_BASE as usize];
    let mut n = 0;
    while addr > 0 || n == 0 {
        let d = (addr % HEX_BASE as u64) as u8;
        let ch = if d < DECIMAL_BASE as u8 { DIGIT_ZERO + d } else { DIGIT_A + (d - DECIMAL_BASE as u8) };
        unsafe { *tmp.as_mut_ptr().add(n) = ch };
        n += 1;
        addr /= HEX_BASE as u64;
    }
    let mut i = 0;
    while i < n {
        unsafe { *buf.add(label.len() + i) = *tmp.as_ptr().add(n - 1 - i) };
        i += 1;
    }
    unsafe { alloc_str_bytes(buf, label.len() + n) }
}

pub unsafe fn parse_lua_number(ptr: *const u8, len: usize, base: Option<i64>) -> u64 {
    let mut i = 0;
    let mut end = len;
    while i < end && is_ascii_space(unsafe { *ptr.add(i) }) {
        i += 1;
    }
    while end > i && is_ascii_space(unsafe { *ptr.add(end - 1) }) {
        end -= 1;
    }
    if i >= end {
        return VAL_NIL;
    }
    if let Some(radix) = base {
        return unsafe { parse_int_radix(ptr.add(i), end - i, radix) };
    }
    unsafe { parse_dec_or_float(ptr.add(i), end - i) }
}

fn is_ascii_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r' | b'\x0B' | b'\x0C')
}

unsafe fn parse_int_radix(ptr: *const u8, len: usize, radix: i64) -> u64 {
    if radix < RADIX_MIN || radix > RADIX_MAX {
        unsafe { crate::stdlib::raise_msg(b"bad argument #2 to 'tonumber' (base out of range)") };
    }
    let (neg, start) = unsafe { consume_sign(ptr, len) };
    if start >= len {
        return VAL_NIL;
    }
    let mut acc: u64 = 0;
    let mut i = start;
    while i < len {
        let Some(d) = digit_val(unsafe { *ptr.add(i) }, radix as u64) else {
            return VAL_NIL;
        };
        acc = acc.wrapping_mul(radix as u64).wrapping_add(d);
        i += 1;
    }
    box_int_or_float(if neg { (acc as i64).wrapping_neg() } else { acc as i64 })
}

unsafe fn consume_sign(ptr: *const u8, len: usize) -> (bool, usize) {
    if len == 0 {
        return (false, 0);
    }
    match unsafe { *ptr } {
        b'-' => (true, 1),
        b'+' => (false, 1),
        _ => (false, 0),
    }
}

fn digit_val(b: u8, radix: u64) -> Option<u64> {
    let val = if b.is_ascii_digit() {
        (b - DIGIT_ZERO) as u64
    } else if b.is_ascii_lowercase() {
        (b - DIGIT_A) as u64 + DECIMAL_BASE as u64
    } else if b.is_ascii_uppercase() {
        (b - b'A') as u64 + DECIMAL_BASE as u64
    } else {
        return None;
    };
    (val < radix).then_some(val)
}

unsafe fn parse_dec_or_float(ptr: *const u8, len: usize) -> u64 {
    let (neg, mut i) = unsafe { consume_sign(ptr, len) };
    let mut int_val: f64 = 0.0;
    let mut exact_i: u64 = 0;
    let mut has_digits = false;
    while i < len && unsafe { *ptr.add(i) }.is_ascii_digit() {
        let d = (unsafe { *ptr.add(i) } - DIGIT_ZERO) as u64;
        has_digits = true;
        int_val = int_val * DECIMAL_BASE as f64 + d as f64;
        exact_i = exact_i.wrapping_mul(DECIMAL_BASE as u64).wrapping_add(d);
        i += 1;
    }
    if i == len && has_digits && exact_i <= I48_MAX as u64 {
        return box_i48(if neg { -(exact_i as i64) } else { exact_i as i64 });
    }
    unsafe { parse_float_tail(ptr, i, len, neg, int_val, has_digits) }
}

unsafe fn parse_float_tail(ptr: *const u8, i: usize, len: usize, neg: bool, acc: f64, has_digits: bool) -> u64 {
    let (next_i, next_acc, any_digits) = unsafe { parse_frac(ptr, i, len, acc, has_digits) };
    if !any_digits {
        return VAL_NIL;
    }
    let Some((final_i, final_acc)) = (unsafe { parse_exponent(ptr, next_i, len, next_acc) }) else {
        return VAL_NIL;
    };
    if final_i != len {
        return VAL_NIL;
    }
    (if neg { -final_acc } else { final_acc }).to_bits()
}

unsafe fn parse_frac(ptr: *const u8, mut i: usize, len: usize, mut acc: f64, mut has_digits: bool) -> (usize, f64, bool) {
    if i >= len || unsafe { *ptr.add(i) } != b'.' {
        return (i, acc, has_digits);
    }
    i += 1;
    let mut scale = 1.0_f64;
    while i < len && unsafe { *ptr.add(i) }.is_ascii_digit() {
        has_digits = true;
        scale *= DECIMAL_BASE as f64;
        acc += ((unsafe { *ptr.add(i) } - DIGIT_ZERO) as f64) / scale;
        i += 1;
    }
    (i, acc, has_digits)
}

unsafe fn parse_exponent(ptr: *const u8, mut i: usize, len: usize, mut acc: f64) -> Option<(usize, f64)> {
    if i >= len || !matches!(unsafe { *ptr.add(i) }, b'e' | b'E') {
        return Some((i, acc));
    }
    i += 1;
    let (exp_neg, off) = unsafe { consume_sign(ptr.add(i), len - i) };
    i += off;
    if i >= len || !unsafe { *ptr.add(i) }.is_ascii_digit() {
        return None;
    }
    let mut exp: i32 = 0;
    while i < len && unsafe { *ptr.add(i) }.is_ascii_digit() {
        exp = exp.saturating_mul(DECIMAL_BASE as i32) + (unsafe { *ptr.add(i) } - DIGIT_ZERO) as i32;
        i += 1;
    }
    let mut p = 0;
    while p < exp {
        acc = if exp_neg { acc / DECIMAL_BASE as f64 } else { acc * DECIMAL_BASE as f64 };
        p += 1;
    }
    Some((i, acc))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn rt_str_format(nargs: usize, args: *const u64) -> u64 {
    if nargs == 0 || tag_of(unsafe { *args }) != TAG_STR {
        unsafe { crate::stdlib::raise_msg(b"bad argument #1 to 'format' (string expected)") };
    }
    let mark = unsafe { gc::root_mark() };
    let mut k = 0;
    while k < nargs {
        unsafe { gc::root_push(*args.add(k)) };
        k += 1;
    }
    let res = unsafe { run_format_loop(mark, nargs) };
    unsafe { gc::root_restore(mark) };
    res
}

unsafe fn run_format_loop(mark: *mut u64, nargs: usize) -> u64 {
    const FMT_CAP: usize = 512;
    let mut out = [0_u8; FMT_CAP];
    let mut out_len = 0;
    let mut arg_idx = 1;
    let mut i = 0;
    let (_, fmt_len) = unsafe { str_bytes(*mark) };
    while i < fmt_len {
        let (fmt_ptr, _) = unsafe { str_bytes(*mark) };
        let ch = unsafe { *fmt_ptr.add(i) };
        if ch != b'%' {
            out_len = push_fmt_byte(out.as_mut_ptr(), out_len, FMT_CAP, ch);
            i += 1;
            continue;
        }
        i += 1;
        let (next_i, added) = unsafe { format_spec(fmt_ptr, fmt_len, i, mark, nargs, &mut arg_idx, out.as_mut_ptr(), out_len, FMT_CAP) };
        i = next_i;
        out_len = added;
    }
    unsafe { alloc_str_bytes(out.as_ptr(), out_len) }
}

fn push_fmt_byte(buf: *mut u8, len: usize, cap: usize, b: u8) -> usize {
    if len < cap {
        unsafe { *buf.add(len) = b };
        len + 1
    } else {
        len
    }
}

unsafe fn format_spec(
    fmt_ptr: *const u8,
    fmt_len: usize,
    mut i: usize,
    mark: *mut u64,
    nargs: usize,
    arg_idx: &mut usize,
    out: *mut u8,
    out_len: usize,
    cap: usize,
) -> (usize, usize) {
    if i < fmt_len && unsafe { *fmt_ptr.add(i) } == b'%' {
        return (i + 1, push_fmt_byte(out, out_len, cap, b'%'));
    }
    let mut prec: Option<usize> = None;
    if i < fmt_len && unsafe { *fmt_ptr.add(i) } == b'.' {
        i += 1;
        let (next_i, p) = unsafe { read_format_prec(fmt_ptr, fmt_len, i) };
        i = next_i;
        prec = Some(p);
    }
    if i >= fmt_len || *arg_idx >= nargs {
        return (fmt_len, out_len);
    }
    let spec = unsafe { *fmt_ptr.add(i) };
    let val = unsafe { *mark.add(*arg_idx) };
    *arg_idx += 1;
    (i + 1, unsafe { emit_formatted_arg(spec, prec, val, out, out_len, cap) })
}

unsafe fn read_format_prec(fmt_ptr: *const u8, fmt_len: usize, mut i: usize) -> (usize, usize) {
    let mut p = 0;
    while i < fmt_len && unsafe { *fmt_ptr.add(i) }.is_ascii_digit() {
        p = (p * DECIMAL_BASE as usize + (unsafe { *fmt_ptr.add(i) } - DIGIT_ZERO) as usize).min(MAX_FORMAT_PREC);
        i += 1;
    }
    (i, p)
}

unsafe fn emit_formatted_arg(spec: u8, prec: Option<usize>, val: u64, out: *mut u8, out_len: usize, cap: usize) -> usize {
    let mut tmp = [0_u8; FLOAT_BUF_CAP];
    match spec {
        b'd' | b'i' => {
            let n = crate::val::to_i64_checked(val);
            let nlen = unsafe { write_i64_buf(n, tmp.as_mut_ptr()) };
            append_fmt_slice(out, out_len, cap, tmp.as_ptr(), nlen)
        }
        b's' => {
            let s = unsafe { rt_tostring(val) };
            let (sp, sl) = unsafe { str_bytes(s) };
            append_fmt_slice(out, out_len, cap, sp, sl)
        }
        b'f' | b'g' => {
            let f = crate::val::to_f64_checked(val);
            let p = prec.unwrap_or(DEFAULT_FLOAT_PREC);
            let flen = unsafe { write_float_fmt(f, p, spec == b'g', tmp.as_mut_ptr()) };
            append_fmt_slice(out, out_len, cap, tmp.as_ptr(), flen)
        }
        _ => out_len,
    }
}

unsafe fn write_float_fmt(mut f: f64, prec: usize, trimmed: bool, buf: *mut u8) -> usize {
    let mut pos = 0;
    if (f.to_bits() & SIGN_BIT_U64) != 0 {
        unsafe { *buf = b'-' };
        pos = 1;
        f = f64::from_bits(f.to_bits() & !SIGN_BIT_U64);
    }
    pos + unsafe { write_fixed_trimmed(f, prec, buf.add(pos), trimmed) }
}

fn append_fmt_slice(out: *mut u8, out_len: usize, cap: usize, src: *const u8, len: usize) -> usize {
    let take = len.min(cap.saturating_sub(out_len));
    if take > 0 {
        unsafe { sys::memcpy(out.add(out_len).cast(), src.cast(), take) };
    }
    out_len + take
}
