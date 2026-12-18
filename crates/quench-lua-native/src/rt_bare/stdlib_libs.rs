//! Lua math, bit/bit32, table, string, and io standard library modules in bare runtime.

use crate::abi::*;
use crate::def_lua_fn;
use crate::gc;
use crate::math_rt;
use crate::stdlib::{arg_at, raise_msg};
use crate::str_fmt::{rt_str_format, rt_tostring};
use crate::string::{alloc_str_bytes, box_int_or_float, str_bytes, str_sub_impl};
use crate::sys;
use crate::table::{rt_tbl_get_int, rt_tbl_len, rt_tbl_new, rt_tbl_set_int};
use crate::val::{extract_num, floor_f64, req_num, to_f64_checked, to_i64_checked, Num};

const PAIR_ARGS: usize = 2;
const TRIPLE_ARGS: usize = 3;
const BYTE_MASK_MAX: i64 = 255;

def_lua_fn!(pub static LUA_FN_MATH_ABS = fn_math_abs);
def_lua_fn!(pub static LUA_FN_MATH_FLOOR = fn_math_floor);
def_lua_fn!(pub static LUA_FN_MATH_CEIL = fn_math_ceil);
def_lua_fn!(pub static LUA_FN_MATH_SQRT = fn_math_sqrt);
def_lua_fn!(pub static LUA_FN_MATH_SIN = fn_math_sin);
def_lua_fn!(pub static LUA_FN_MATH_COS = fn_math_cos);
def_lua_fn!(pub static LUA_FN_MATH_MIN = fn_math_min);
def_lua_fn!(pub static LUA_FN_MATH_MAX = fn_math_max);
def_lua_fn!(pub static LUA_FN_MATH_FMOD = fn_math_fmod);
def_lua_fn!(pub static LUA_FN_MATH_TYPE = fn_math_type);

def_lua_fn!(pub static LUA_FN_BIT_BAND = fn_bit_band);
def_lua_fn!(pub static LUA_FN_BIT_BOR = fn_bit_bor);
def_lua_fn!(pub static LUA_FN_BIT_BXOR = fn_bit_bxor);
def_lua_fn!(pub static LUA_FN_BIT_BNOT = fn_bit_bnot);
def_lua_fn!(pub static LUA_FN_BIT_LSHIFT = fn_bit_lshift);
def_lua_fn!(pub static LUA_FN_BIT_RSHIFT = fn_bit_rshift);

def_lua_fn!(pub static LUA_FN_TBL_NEW = fn_tbl_new);
def_lua_fn!(pub static LUA_FN_TBL_INSERT = fn_tbl_insert);
def_lua_fn!(pub static LUA_FN_TBL_REMOVE = fn_tbl_remove);
def_lua_fn!(pub static LUA_FN_TBL_CONCAT = fn_tbl_concat);

def_lua_fn!(pub static LUA_FN_STR_LEN = fn_str_len);
def_lua_fn!(pub static LUA_FN_STR_SUB = fn_str_sub);
def_lua_fn!(pub static LUA_FN_STR_BYTE = fn_str_byte);
def_lua_fn!(pub static LUA_FN_STR_CHAR = fn_str_char);
def_lua_fn!(pub static LUA_FN_STR_REP = fn_str_rep);
def_lua_fn!(pub static LUA_FN_STR_FORMAT = fn_str_format_closure);

#[unsafe(no_mangle)]
pub extern "C" fn rt_math_sqrt(x: f64) -> f64 {
    math_rt::sqrt_f64(x)
}

#[unsafe(no_mangle)]
pub extern "C" fn rt_math_sin(x: f64) -> f64 {
    math_rt::sin_f64(x)
}

#[unsafe(no_mangle)]
pub extern "C" fn rt_math_cos(x: f64) -> f64 {
    math_rt::cos_f64(x)
}

#[unsafe(no_mangle)]
pub extern "C" fn rt_math_floor(x: f64) -> f64 {
    floor_f64(x)
}

#[unsafe(no_mangle)]
pub extern "C" fn rt_math_abs(x: f64) -> f64 {
    math_rt::abs_f64(x)
}

unsafe extern "C" fn fn_math_abs(_env: u64, nargs: usize, args: *const u64) -> u64 {
    match req_num(unsafe { arg_at(nargs, args, 0) }) {
        Num::Int(i) => box_int_or_float(i.wrapping_abs()),
        Num::Float(f) => math_rt::abs_f64(f).to_bits(),
    }
}

unsafe extern "C" fn fn_math_floor(_env: u64, nargs: usize, args: *const u64) -> u64 {
    match req_num(unsafe { arg_at(nargs, args, 0) }) {
        Num::Int(i) => box_int_or_float(i),
        Num::Float(f) => float_to_int_or_float(floor_f64(f)),
    }
}

unsafe extern "C" fn fn_math_ceil(_env: u64, nargs: usize, args: *const u64) -> u64 {
    match req_num(unsafe { arg_at(nargs, args, 0) }) {
        Num::Int(i) => box_int_or_float(i),
        Num::Float(f) => float_to_int_or_float(-floor_f64(-f)),
    }
}

#[inline]
fn float_to_int_or_float(f: f64) -> u64 {
    let i = f as i64;
    if (i as f64) == f && fits_i48(i) { box_i48(i) } else { f.to_bits() }
}

unsafe extern "C" fn fn_math_sqrt(_env: u64, nargs: usize, args: *const u64) -> u64 {
    math_rt::sqrt_f64(to_f64_checked(unsafe { arg_at(nargs, args, 0) })).to_bits()
}

unsafe extern "C" fn fn_math_sin(_env: u64, nargs: usize, args: *const u64) -> u64 {
    math_rt::sin_f64(to_f64_checked(unsafe { arg_at(nargs, args, 0) })).to_bits()
}

unsafe extern "C" fn fn_math_cos(_env: u64, nargs: usize, args: *const u64) -> u64 {
    math_rt::cos_f64(to_f64_checked(unsafe { arg_at(nargs, args, 0) })).to_bits()
}

unsafe extern "C" fn fn_math_min(_env: u64, nargs: usize, args: *const u64) -> u64 {
    if nargs == 0 {
        unsafe { raise_msg(b"bad argument #1 to 'min'") };
    }
    let mut best = unsafe { *args };
    let mut i = 1;
    while i < nargs {
        let cur = unsafe { *args.add(i) };
        if unsafe { crate::val::rt_val_lt(cur, best) } {
            best = cur;
        }
        i += 1;
    }
    best
}

unsafe extern "C" fn fn_math_max(_env: u64, nargs: usize, args: *const u64) -> u64 {
    if nargs == 0 {
        unsafe { raise_msg(b"bad argument #1 to 'max'") };
    }
    let mut best = unsafe { *args };
    let mut i = 1;
    while i < nargs {
        let cur = unsafe { *args.add(i) };
        if unsafe { crate::val::rt_val_lt(best, cur) } {
            best = cur;
        }
        i += 1;
    }
    best
}

unsafe extern "C" fn fn_math_fmod(_env: u64, nargs: usize, args: *const u64) -> u64 {
    let a = req_num(unsafe { arg_at(nargs, args, 0) });
    let b = req_num(unsafe { arg_at(nargs, args, 1) });
    match (a, b) {
        (Num::Int(x), Num::Int(y)) if y != 0 => box_int_or_float(x.wrapping_rem(y)),
        (Num::Int(_), Num::Int(_)) => unsafe { raise_msg(b"bad argument #2 to 'fmod' (zero)") },
        _ => fmod_f64_bits(a.as_f64(), b.as_f64()),
    }
}

fn fmod_f64_bits(fa: f64, fb: f64) -> u64 {
    if fb == 0.0 || fa != fa || fb != fb || math_rt::abs_f64(fa) == f64::INFINITY {
        return f64::NAN.to_bits();
    }
    if math_rt::abs_f64(fb) == f64::INFINITY {
        return fa.to_bits();
    }
    let q = fa / fb;
    let t = if q >= 0.0 { floor_f64(q) } else { -floor_f64(-q) };
    (fa - t * fb).to_bits()
}

unsafe extern "C" fn fn_math_type(_env: u64, nargs: usize, args: *const u64) -> u64 {
    let v = unsafe { arg_at(nargs, args, 0) };
    let name: &[u8] = if tag_of(v) == TAG_INT {
        b"integer"
    } else if is_float(v) {
        b"float"
    } else {
        return VAL_NIL;
    };
    unsafe { alloc_str_bytes(name.as_ptr(), name.len()) }
}

unsafe extern "C" fn fn_bit_band(_env: u64, nargs: usize, args: *const u64) -> u64 {
    let mut acc = if nargs == 0 { -1_i64 } else { to_i64_checked(unsafe { *args }) };
    let mut i = 1;
    while i < nargs {
        acc &= to_i64_checked(unsafe { *args.add(i) });
        i += 1;
    }
    box_int_or_float(acc)
}

unsafe extern "C" fn fn_bit_bor(_env: u64, nargs: usize, args: *const u64) -> u64 {
    let mut acc = 0_i64;
    let mut i = 0;
    while i < nargs {
        acc |= to_i64_checked(unsafe { *args.add(i) });
        i += 1;
    }
    box_int_or_float(acc)
}

unsafe extern "C" fn fn_bit_bxor(_env: u64, nargs: usize, args: *const u64) -> u64 {
    let mut acc = 0_i64;
    let mut i = 0;
    while i < nargs {
        acc ^= to_i64_checked(unsafe { *args.add(i) });
        i += 1;
    }
    box_int_or_float(acc)
}

unsafe extern "C" fn fn_bit_bnot(_env: u64, nargs: usize, args: *const u64) -> u64 {
    box_int_or_float(!to_i64_checked(unsafe { arg_at(nargs, args, 0) }))
}

unsafe extern "C" fn fn_bit_lshift(_env: u64, nargs: usize, args: *const u64) -> u64 {
    unsafe { crate::val::rt_shl(arg_at(nargs, args, 0), arg_at(nargs, args, 1)) }
}

unsafe extern "C" fn fn_bit_rshift(_env: u64, nargs: usize, args: *const u64) -> u64 {
    unsafe { crate::val::rt_shr(arg_at(nargs, args, 0), arg_at(nargs, args, 1)) }
}

unsafe extern "C" fn fn_tbl_new(_env: u64, nargs: usize, args: *const u64) -> u64 {
    let narr = extract_num(unsafe { arg_at(nargs, args, 0) }).map_or(0, |n| n.as_f64().max(0.0) as usize);
    let nrec = extract_num(unsafe { arg_at(nargs, args, 1) }).map_or(0, |n| n.as_f64().max(0.0) as usize);
    unsafe { rt_tbl_new(narr, nrec) }
}

unsafe extern "C" fn fn_tbl_insert(_env: u64, nargs: usize, args: *const u64) -> u64 {
    let tbl = unsafe { arg_at(nargs, args, 0) };
    let mark = unsafe { gc::root_mark() };
    unsafe { gc::root_push(tbl) };
    let end = unsafe { rt_tbl_len(*mark) } + 1;
    if nargs == PAIR_ARGS {
        unsafe {
            rt_tbl_set_int(*mark, end, *args.add(1));
            gc::root_restore(mark);
        }
        return VAL_NIL;
    }
    if nargs < TRIPLE_ARGS {
        unsafe { gc::root_restore(mark) };
        unsafe { raise_msg(b"wrong number of arguments to 'insert'") };
    }
    let pos = to_i64_checked(unsafe { *args.add(1) });
    unsafe { gc::root_push(*args.add(PAIR_ARGS)) };
    let mut i = end;
    while i > pos {
        unsafe {
            let prev = rt_tbl_get_int(*mark, i - 1);
            rt_tbl_set_int(*mark, i, prev);
        }
        i -= 1;
    }
    unsafe {
        rt_tbl_set_int(*mark, pos, *mark.add(1));
        gc::root_restore(mark);
    }
    VAL_NIL
}

unsafe extern "C" fn fn_tbl_remove(_env: u64, nargs: usize, args: *const u64) -> u64 {
    let tbl = unsafe { arg_at(nargs, args, 0) };
    let len = unsafe { rt_tbl_len(tbl) };
    let pos = if nargs >= PAIR_ARGS && unsafe { *args.add(1) } != VAL_NIL {
        to_i64_checked(unsafe { *args.add(1) })
    } else {
        len
    };
    let mark = unsafe { gc::root_mark() };
    unsafe {
        gc::root_push(tbl);
        let res = rt_tbl_get_int(*mark, pos);
        gc::root_push(res);
        let mut i = pos;
        while i < len {
            let next = rt_tbl_get_int(*mark, i + 1);
            rt_tbl_set_int(*mark, i, next);
            i += 1;
        }
        rt_tbl_set_int(*mark, len, VAL_NIL);
        let out = *mark.add(1);
        gc::root_restore(mark);
        out
    }
}

unsafe extern "C" fn fn_tbl_concat(_env: u64, nargs: usize, args: *const u64) -> u64 {
    let tbl = unsafe { arg_at(nargs, args, 0) };
    let sep = if nargs >= PAIR_ARGS && unsafe { *args.add(1) } != VAL_NIL {
        unsafe { rt_tostring(*args.add(1)) }
    } else {
        unsafe { alloc_str_bytes(b"".as_ptr(), 0) }
    };
    let len = unsafe { rt_tbl_len(tbl) };
    let start = if nargs >= TRIPLE_ARGS { to_i64_checked(unsafe { *args.add(PAIR_ARGS) }) } else { 1 };
    let stop = if nargs > TRIPLE_ARGS { to_i64_checked(unsafe { *args.add(TRIPLE_ARGS) }) } else { len };
    unsafe { tbl_concat_range(tbl, sep, start, stop) }
}

unsafe fn tbl_concat_range(tbl: u64, sep: u64, start: i64, stop: i64) -> u64 {
    if stop < start {
        return unsafe { alloc_str_bytes(b"".as_ptr(), 0) };
    }
    let mark = unsafe { gc::root_mark() };
    unsafe {
        gc::root_push(tbl);
        gc::root_push(sep);
        let init = alloc_str_bytes(b"".as_ptr(), 0);
        gc::root_push(init);
    }
    let mut i = start;
    while i <= stop {
        if i > start {
            let acc = unsafe { crate::string::rt_str_concat(*mark.add(PAIR_ARGS), *mark.add(1)) };
            unsafe { *mark.add(PAIR_ARGS) = acc };
        }
        let item = unsafe { rt_tbl_get_int(*mark, i) };
        let next = unsafe { crate::string::rt_str_concat(*mark.add(PAIR_ARGS), item) };
        unsafe { *mark.add(PAIR_ARGS) = next };
        i += 1;
    }
    let out = unsafe { *mark.add(PAIR_ARGS) };
    unsafe { gc::root_restore(mark) };
    out
}

unsafe extern "C" fn fn_str_len(_env: u64, nargs: usize, args: *const u64) -> u64 {
    let s = unsafe { rt_tostring(arg_at(nargs, args, 0)) };
    let (_, len) = unsafe { str_bytes(s) };
    box_int_or_float(len as i64)
}

unsafe extern "C" fn fn_str_sub(_env: u64, nargs: usize, args: *const u64) -> u64 {
    let s = unsafe { rt_tostring(arg_at(nargs, args, 0)) };
    let i_raw = to_i64_checked(unsafe { arg_at(nargs, args, 1) });
    let j_arg = unsafe { arg_at(nargs, args, PAIR_ARGS) };
    let j_raw = if j_arg == VAL_NIL { -1 } else { to_i64_checked(j_arg) };
    unsafe { str_sub_impl(s, i_raw, j_raw) }
}

unsafe extern "C" fn fn_str_byte(_env: u64, nargs: usize, args: *const u64) -> u64 {
    let s = unsafe { rt_tostring(arg_at(nargs, args, 0)) };
    let (ptr, len_u) = unsafe { str_bytes(s) };
    let len = len_u as i64;
    let pos_arg = unsafe { arg_at(nargs, args, 1) };
    let raw = if pos_arg == VAL_NIL { 1 } else { to_i64_checked(pos_arg) };
    let pos = if raw >= 0 { raw } else { len + raw + 1 };
    if pos < 1 || pos > len {
        return VAL_NIL;
    }
    box_i48(unsafe { *ptr.add((pos - 1) as usize) } as i64)
}

unsafe extern "C" fn fn_str_char(_env: u64, nargs: usize, args: *const u64) -> u64 {
    const CHAR_STACK_CAP: usize = 128;
    if nargs > CHAR_STACK_CAP {
        unsafe { raise_msg(b"too many arguments to 'char'") };
    }
    let mut buf = [0_u8; CHAR_STACK_CAP];
    let mut k = 0;
    while k < nargs {
        let code = to_i64_checked(unsafe { *args.add(k) });
        if code < 0 || code > BYTE_MASK_MAX {
            unsafe { raise_msg(b"bad argument to 'char' (value out of range)") };
        }
        unsafe { *buf.as_mut_ptr().add(k) = code as u8 };
        k += 1;
    }
    unsafe { alloc_str_bytes(buf.as_ptr(), nargs) }
}

unsafe extern "C" fn fn_str_rep(_env: u64, nargs: usize, args: *const u64) -> u64 {
    let s = unsafe { rt_tostring(arg_at(nargs, args, 0)) };
    let n = to_i64_checked(unsafe { arg_at(nargs, args, 1) });
    if n <= 0 {
        return unsafe { alloc_str_bytes(b"".as_ptr(), 0) };
    }
    let mark = unsafe { gc::root_mark() };
    unsafe { gc::root_push(s) };
    let (_, sl) = unsafe { str_bytes(s) };
    let total = sl * (n as usize);
    if total == 1 {
        let (sp, _) = unsafe { str_bytes(*mark) };
        let b = unsafe { *sp };
        unsafe { gc::root_restore(mark) };
        return unsafe { alloc_str_bytes(&raw const b, 1) };
    }
    let obj = unsafe { gc::alloc_bytes(STR_INLINE_DATA_OFF + total + 1) };
    let (sp, _) = unsafe { str_bytes(*mark) };
    unsafe {
        let dst = obj.add(STR_INLINE_DATA_OFF);
        let mut k = 0;
        while k < n as usize {
            sys::memcpy(dst.add(k * sl).cast(), sp.cast(), sl);
            k += 1;
        }
        *dst.add(total) = 0;
        *(obj.add(STR_HDR_OFF) as *mut u64) = make_hdr(KIND_STR, STR_SUB_INLINE, 0);
        *(obj.add(STR_LEN_OFF) as *mut u64) = total as u64;
        *(obj.add(STR_HASH_OFF) as *mut u64) = crate::string::compute_hash(dst, total);
        gc::root_restore(mark);
    }
    (obj as u64 & PAYLOAD_MASK) | TAG_STR_BASE
}

unsafe extern "C" fn fn_str_format_closure(_env: u64, nargs: usize, args: *const u64) -> u64 {
    unsafe { rt_str_format(nargs, args) }
}
