//! Core Lua 5.4 base library, CLI arg setup, error/pcall, and I/O in bare runtime.

use crate::abi::*;
use crate::closure::UniformFn;
use crate::gc;
use crate::str_fmt::{rt_tostring, write_i64_buf, write_lua_float};
use crate::string::{alloc_str_bytes, box_int_or_float, parse_lua_number, str_bytes};
use crate::sys;
use crate::table::{raw_get, rt_getmetatable, rt_setmetatable, rt_tbl_get, rt_tbl_len, rt_tbl_new, rt_tbl_set, rt_tbl_set_int};
use crate::unwind;
use crate::val::{extract_num, to_i64_checked, Num};

pub use crate::math_rt::pow_f64 as math_pow_f64;

const ERR_LINE_BUF: usize = 64;
const ERR_EXIT_CODE: i32 = 1;
const MIN_ARGS_TWO: usize = 2;
const PAIR_RETS: usize = 2;
const TRIPLE_RETS: usize = 3;
const RAW_CHAR_SPACE: usize = 32;

#[repr(C)]
pub struct StaticClosure {
    pub hdr: u64,
    pub func: UniformFn,
}

#[inline]
pub fn closure_val(sc: &'static StaticClosure) -> u64 {
    let ptr = sc as *const StaticClosure as u64;
    (ptr & PAYLOAD_MASK) | TAG_FN_BASE
}

#[macro_export]
macro_rules! def_lua_fn {
    ($vis:vis static $sym:ident = $handler:path) => {
        #[unsafe(no_mangle)]
        $vis static $sym: $crate::stdlib::StaticClosure = $crate::stdlib::StaticClosure {
            hdr: $crate::abi::make_hdr($crate::abi::KIND_CLOSURE, 0, 0),
            func: $handler,
        };
    };
}

def_lua_fn!(pub static LUA_FN_PRINT = fn_print);
def_lua_fn!(pub static LUA_FN_ERROR = fn_error);
def_lua_fn!(pub static LUA_FN_ASSERT = fn_assert);
def_lua_fn!(pub static LUA_FN_PCALL = fn_pcall);
def_lua_fn!(pub static LUA_FN_TONUMBER = fn_tonumber);
def_lua_fn!(pub static LUA_FN_TOSTRING = fn_tostring);
def_lua_fn!(pub static LUA_FN_TYPE = fn_type);
def_lua_fn!(pub static LUA_FN_NEXT = fn_next);
def_lua_fn!(pub static LUA_FN_PAIRS = fn_pairs);
def_lua_fn!(pub static LUA_FN_IPAIRS = fn_ipairs);
def_lua_fn!(static LUA_FN_IPAIRS_STEP = fn_ipairs_step);
def_lua_fn!(pub static LUA_FN_SETMETATABLE = fn_setmetatable);
def_lua_fn!(pub static LUA_FN_GETMETATABLE = fn_getmetatable);
def_lua_fn!(pub static LUA_FN_SELECT = fn_select);
def_lua_fn!(pub static LUA_FN_RAWGET = fn_rawget);
def_lua_fn!(pub static LUA_FN_RAWSET = fn_rawset);
def_lua_fn!(pub static LUA_FN_RAWEQUAL = fn_rawequal);
def_lua_fn!(pub static LUA_FN_RAWLEN = fn_rawlen);
def_lua_fn!(pub static LUA_FN_REQUIRE = fn_require);
def_lua_fn!(pub static LUA_FN_IO_WRITE = fn_io_write);
def_lua_fn!(pub static LUA_FN_IO_FLUSH = fn_io_flush);

pub unsafe fn init_arg_table(argc: usize, argv: *const *const u8) {
    let tbl = unsafe { rt_tbl_new(argc, 0) };
    unsafe { gc::LUA_ARG_TABLE = tbl };
    let mut i = 0;
    while i < argc {
        let cstr = unsafe { *argv.add(i) };
        let len = unsafe { crate::cstr_len(cstr) };
        let s = unsafe { alloc_str_bytes(cstr, len) };
        unsafe { rt_tbl_set_int(gc::LUA_ARG_TABLE, i as i64, s) };
        i += 1;
    }
}

pub unsafe fn raise_msg(msg: &[u8]) -> ! {
    if unsafe { unwind::has_active_handler() } {
        let s = unsafe { alloc_str_bytes(msg.as_ptr(), msg.len()) };
        unsafe { unwind::raise_value(s) };
    }
    unsafe {
        sys::write_stderr(b"lua error: ".as_ptr(), b"lua error: ".len());
        sys::write_stderr(msg.as_ptr(), msg.len());
        sys::write_stderr(b"\n".as_ptr(), 1);
        sys::exit_group(ERR_EXIT_CODE);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn rt_raise_index_nil() -> ! {
    unsafe { raise_msg(b"attempt to index a nil value") }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn rt_dead_call(_cls: u64, _argc: usize, _argv: *const u64) -> u64 {
    unsafe { raise_msg(b"attempt to call unreachable function") }
}

pub unsafe fn fatal_uncaught_error(err: u64) -> ! {
    let s = unsafe { rt_tostring(err) };
    let (p, l) = unsafe { str_bytes(s) };
    unsafe {
        sys::write_stderr(b"lua error: ".as_ptr(), b"lua error: ".len());
        sys::write_stderr(p, l);
        sys::write_stderr(b"\n".as_ptr(), 1);
        sys::exit_group(ERR_EXIT_CODE);
    }
}

#[inline]
pub(crate) unsafe fn arg_at(nargs: usize, args: *const u64, idx: usize) -> u64 {
    if idx < nargs { unsafe { *args.add(idx) } } else { VAL_NIL }
}

unsafe fn write_val_stdout(v: u64) {
    let mut buf = [0_u8; ERR_LINE_BUF];
    match tag_of(v) {
        TAG_INT => {
            let len = unsafe { write_i64_buf(unbox_i48(v), buf.as_mut_ptr()) };
            unsafe { sys::write_stdout(buf.as_ptr(), len) };
        }
        TAG_STR => {
            let (p, l) = unsafe { str_bytes(v) };
            unsafe { sys::write_stdout(p, l) };
        }
        _ if is_float(v) => {
            let len = unsafe { write_lua_float(f64::from_bits(v), buf.as_mut_ptr()) };
            unsafe { sys::write_stdout(buf.as_ptr(), len) };
        }
        _ => {
            let s = unsafe { rt_tostring(v) };
            let (p, l) = unsafe { str_bytes(s) };
            unsafe { sys::write_stdout(p, l) };
        }
    }
}

unsafe extern "C" fn fn_print(_env: u64, nargs: usize, args: *const u64) -> u64 {
    let mut i = 0;
    while i < nargs {
        if i > 0 {
            unsafe { sys::write_stdout(b"\t".as_ptr(), 1) };
        }
        unsafe { write_val_stdout(*args.add(i)) };
        i += 1;
    }
    unsafe { sys::write_stdout(b"\n".as_ptr(), 1) };
    VAL_NIL
}

unsafe extern "C" fn fn_io_write(_env: u64, nargs: usize, args: *const u64) -> u64 {
    let mut i = 0;
    while i < nargs {
        let v = unsafe { *args.add(i) };
        if i == 0 && (tag_of(v) == TAG_TBL || tag_of(v) == TAG_OBJ) {
            i += 1;
            continue;
        }
        unsafe { write_val_stdout(v) };
        i += 1;
    }
    crate::stdlib_mods::io_table()
}

unsafe extern "C" fn fn_io_flush(_env: u64, _nargs: usize, _args: *const u64) -> u64 {
    unsafe { sys::flush_stdout() };
    VAL_TRUE
}

unsafe extern "C" fn fn_tostring(_env: u64, nargs: usize, args: *const u64) -> u64 {
    if nargs == 0 {
        unsafe { raise_msg(b"bad argument #1 to 'tostring'") };
    }
    unsafe { rt_tostring(*args) }
}

unsafe extern "C" fn fn_tonumber(_env: u64, nargs: usize, args: *const u64) -> u64 {
    if nargs == 0 {
        unsafe { raise_msg(b"bad argument #1 to 'tonumber'") };
    }
    let v = unsafe { *args };
    let base_v = unsafe { arg_at(nargs, args, 1) };
    if base_v == VAL_NIL {
        return match tag_of(v) {
            TAG_INT => v,
            _ if is_float(v) => v,
            TAG_STR => {
                let (p, l) = unsafe { str_bytes(v) };
                unsafe { parse_lua_number(p, l, None) }
            }
            _ => VAL_NIL,
        };
    }
    let base = to_i64_checked(base_v);
    if tag_of(v) != TAG_STR {
        unsafe { raise_msg(b"bad argument #1 to 'tonumber' (string expected)") };
    }
    let (p, l) = unsafe { str_bytes(v) };
    unsafe { parse_lua_number(p, l, Some(base)) }
}

unsafe extern "C" fn fn_type(_env: u64, nargs: usize, args: *const u64) -> u64 {
    if nargs == 0 {
        unsafe { raise_msg(b"bad argument #1 to 'type'") };
    }
    let v = unsafe { *args };
    let name: &[u8] = match tag_of(v) {
        TAG_NIL_BOOL if v == VAL_NIL => b"nil",
        TAG_NIL_BOOL => b"boolean",
        TAG_INT => b"number",
        TAG_STR => b"string",
        TAG_FN => b"function",
        _ if is_float(v) => b"number",
        _ => b"table",
    };
    unsafe { alloc_str_bytes(name.as_ptr(), name.len()) }
}

unsafe extern "C" fn fn_error(_env: u64, nargs: usize, args: *const u64) -> u64 {
    let v = unsafe { arg_at(nargs, args, 0) };
    unsafe { unwind::raise_value(v) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn rt_assert_fail(has_msg: u8, msg: u64) -> ! {
    if has_msg != 0 {
        unsafe { unwind::raise_value(msg) };
    }
    unsafe { raise_msg(b"assertion failed!") }
}

unsafe extern "C" fn fn_assert(_env: u64, nargs: usize, args: *const u64) -> u64 {
    let cond = unsafe { arg_at(nargs, args, 0) };
    if is_truthy(cond) {
        return unsafe { return_all(nargs, args) };
    }
    if nargs >= MIN_ARGS_TWO {
        unsafe { unwind::raise_value(*args.add(1)) };
    }
    unsafe { raise_msg(b"assertion failed!") }
}

unsafe fn return_all(nargs: usize, args: *const u64) -> u64 {
    if nargs == 0 {
        unsafe { gc::EXTRA_RET_COUNT = 0 };
        return VAL_NIL;
    }
    let limit = nargs.min(RAW_CHAR_SPACE).min(gc::EXTRA_RETS_CAP);
    unsafe { gc::EXTRA_RET_COUNT = limit };
    let rets = (&raw mut gc::EXTRA_RETS).cast::<u64>();
    let mut i = 1;
    while i < limit {
        unsafe { *rets.add(i) = *args.add(i) };
        i += 1;
    }
    unsafe { *args }
}

unsafe extern "C" fn fn_pcall(_env: u64, nargs: usize, args: *const u64) -> u64 {
    if nargs == 0 {
        unsafe { raise_msg(b"bad argument #1 to 'pcall'") };
    }
    let callee = unsafe { *args };
    let call_args = if nargs > 1 { unsafe { args.add(1) } } else { core::ptr::null() };
    let mut err_val = VAL_NIL;
    let (ok, res) = unsafe { unwind::run_protected(callee, nargs - 1, call_args, &raw mut err_val) };
    let rets = (&raw mut gc::EXTRA_RETS).cast::<u64>();
    if ok {
        let sub_count = unsafe { gc::EXTRA_RET_COUNT };
        let mut i = sub_count;
        while i >= MIN_ARGS_TWO && i < gc::EXTRA_RETS_CAP {
            unsafe { *rets.add(i) = *rets.add(i - 1) };
            i -= 1;
        }
        unsafe {
            *rets.add(1) = res;
            gc::EXTRA_RET_COUNT = sub_count + 1;
        }
        VAL_TRUE
    } else {
        unsafe {
            *rets.add(1) = err_val;
            gc::EXTRA_RET_COUNT = PAIR_RETS;
        }
        VAL_FALSE
    }
}

unsafe extern "C" fn fn_setmetatable(_env: u64, nargs: usize, args: *const u64) -> u64 {
    let tbl = unsafe { arg_at(nargs, args, 0) };
    let meta = unsafe { arg_at(nargs, args, 1) };
    unsafe { rt_setmetatable(tbl, meta) }
}

unsafe extern "C" fn fn_getmetatable(_env: u64, nargs: usize, args: *const u64) -> u64 {
    unsafe { rt_getmetatable(arg_at(nargs, args, 0)) }
}

unsafe extern "C" fn fn_next(_env: u64, nargs: usize, args: *const u64) -> u64 {
    let tbl = unsafe { arg_at(nargs, args, 0) };
    let key = unsafe { arg_at(nargs, args, 1) };
    if tag_of(tbl) != TAG_TBL {
        unsafe { raise_msg(b"bad argument #1 to 'next' (table expected)") };
    }
    let (nk, nv) = unsafe { crate::table_iter::next_entry(tbl, key) };
    if nk == VAL_NIL {
        unsafe { gc::EXTRA_RET_COUNT = 1 };
        return VAL_NIL;
    }
    unsafe {
        *(&raw mut gc::EXTRA_RETS).cast::<u64>().add(1) = nv;
        gc::EXTRA_RET_COUNT = PAIR_RETS;
    }
    nk
}

unsafe extern "C" fn fn_pairs(_env: u64, nargs: usize, args: *const u64) -> u64 {
    let tbl = unsafe { arg_at(nargs, args, 0) };
    let rets = (&raw mut gc::EXTRA_RETS).cast::<u64>();
    unsafe {
        *rets.add(1) = tbl;
        *rets.add(MIN_ARGS_TWO) = VAL_NIL;
        gc::EXTRA_RET_COUNT = TRIPLE_RETS;
    }
    closure_val(&LUA_FN_NEXT)
}

unsafe extern "C" fn fn_ipairs(_env: u64, nargs: usize, args: *const u64) -> u64 {
    let tbl = unsafe { arg_at(nargs, args, 0) };
    let rets = (&raw mut gc::EXTRA_RETS).cast::<u64>();
    unsafe {
        *rets.add(1) = tbl;
        *rets.add(MIN_ARGS_TWO) = box_i48(0);
        gc::EXTRA_RET_COUNT = TRIPLE_RETS;
    }
    closure_val(&LUA_FN_IPAIRS_STEP)
}

unsafe extern "C" fn fn_ipairs_step(_env: u64, nargs: usize, args: *const u64) -> u64 {
    let tbl = unsafe { arg_at(nargs, args, 0) };
    let idx = to_i64_checked(unsafe { arg_at(nargs, args, 1) }) + 1;
    let key = box_int_or_float(idx);
    let val = unsafe { rt_tbl_get(tbl, key) };
    if val == VAL_NIL {
        unsafe { gc::EXTRA_RET_COUNT = 1 };
        return VAL_NIL;
    }
    unsafe {
        *(&raw mut gc::EXTRA_RETS).cast::<u64>().add(1) = val;
        gc::EXTRA_RET_COUNT = PAIR_RETS;
    }
    key
}

unsafe extern "C" fn fn_select(_env: u64, nargs: usize, args: *const u64) -> u64 {
    let sel = unsafe { arg_at(nargs, args, 0) };
    if tag_of(sel) == TAG_STR {
        let (p, l) = unsafe { str_bytes(sel) };
        if l >= 1 && unsafe { *p } == b'#' {
            return box_int_or_float((nargs.saturating_sub(1)) as i64);
        }
    }
    let idx = to_i64_checked(sel);
    let rem = nargs.saturating_sub(1) as i64;
    let pos = if idx < 0 { rem + idx + 1 } else { idx };
    if pos < 1 {
        unsafe { raise_msg(b"bad argument #1 to 'select' (index out of range)") };
    }
    let start = pos as usize;
    if start >= nargs {
        unsafe { gc::EXTRA_RET_COUNT = 0 };
        return VAL_NIL;
    }
    unsafe { return_all(nargs - start, args.add(start)) }
}

unsafe extern "C" fn fn_rawget(_env: u64, nargs: usize, args: *const u64) -> u64 {
    let tbl = unsafe { arg_at(nargs, args, 0) };
    let key = unsafe { arg_at(nargs, args, 1) };
    if tag_of(tbl) == TAG_OBJ {
        return unsafe { crate::struct_rt::struct_raw_get(tbl, key) };
    }
    if tag_of(tbl) != TAG_TBL {
        return unsafe { rt_tbl_get(tbl, key) };
    }
    unsafe { raw_get(tbl, key) }
}

unsafe extern "C" fn fn_rawset(_env: u64, nargs: usize, args: *const u64) -> u64 {
    let tbl = unsafe { arg_at(nargs, args, 0) };
    let key = unsafe { arg_at(nargs, args, 1) };
    let val = unsafe { arg_at(nargs, args, MIN_ARGS_TWO) };
    unsafe { rt_tbl_set(tbl, key, val) };
    tbl
}

unsafe extern "C" fn fn_rawequal(_env: u64, nargs: usize, args: *const u64) -> u64 {
    let a = unsafe { arg_at(nargs, args, 0) };
    let b = unsafe { arg_at(nargs, args, 1) };
    if unsafe { crate::val::rt_val_eq(a, b) } { VAL_TRUE } else { VAL_FALSE }
}

unsafe extern "C" fn fn_rawlen(_env: u64, nargs: usize, args: *const u64) -> u64 {
    let v = unsafe { arg_at(nargs, args, 0) };
    if tag_of(v) == TAG_TBL {
        return box_int_or_float(unsafe { rt_tbl_len(v) });
    }
    unsafe { crate::val::rt_len(v) }
}

unsafe extern "C" fn fn_require(_env: u64, nargs: usize, args: *const u64) -> u64 {
    let arg = unsafe { arg_at(nargs, args, 0) };
    if tag_of(arg) == TAG_STR {
        let (p, l) = unsafe { str_bytes(arg) };
        let bytes = unsafe { core::slice::from_raw_parts(p, l) };
        match bytes {
            b"bit" | b"bit32" => return crate::stdlib_mods::bit_table(),
            b"math" => return crate::stdlib_mods::math_table(),
            b"table" => return crate::stdlib_mods::tbl_lib_table(),
            b"string" => return crate::stdlib_mods::str_lib_table(),
            b"io" => return crate::stdlib_mods::io_table(),
            _ => {}
        }
    }
    let _ = extract_num;
    let _ = Num::Int(0);
    unsafe { raise_msg(b"module not found") }
}
