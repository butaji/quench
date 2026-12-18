//! Lua standard library table construction (`math`, `table`, `string`, `bit`, `io`, `io.stdout`).

use crate::abi::*;
use crate::gc;
use crate::stdlib::{closure_val, StaticClosure, LUA_FN_IO_FLUSH, LUA_FN_IO_WRITE};
use crate::stdlib_libs::{
    LUA_FN_BIT_BAND, LUA_FN_BIT_BNOT, LUA_FN_BIT_BOR, LUA_FN_BIT_BXOR, LUA_FN_BIT_LSHIFT,
    LUA_FN_BIT_RSHIFT, LUA_FN_MATH_ABS, LUA_FN_MATH_CEIL, LUA_FN_MATH_COS, LUA_FN_MATH_FLOOR,
    LUA_FN_MATH_FMOD, LUA_FN_MATH_MAX, LUA_FN_MATH_MIN, LUA_FN_MATH_SIN, LUA_FN_MATH_SQRT,
    LUA_FN_MATH_TYPE, LUA_FN_STR_BYTE, LUA_FN_STR_CHAR, LUA_FN_STR_FORMAT, LUA_FN_STR_LEN,
    LUA_FN_STR_REP, LUA_FN_STR_SUB, LUA_FN_TBL_CONCAT, LUA_FN_TBL_INSERT, LUA_FN_TBL_NEW,
    LUA_FN_TBL_REMOVE,
};
use crate::string::{alloc_str_bytes, str_bytes};
use crate::table::{rt_tbl_new, rt_tbl_set};

const MOD_MATH: usize = 0;
const MOD_TBL: usize = 1;
const MOD_STR: usize = 2;
const MOD_BIT: usize = 3;
const MOD_IO: usize = 4;
const MOD_STDOUT: usize = 5;
const MAX_LIB_FIELDS: usize = 16;

pub unsafe fn str_method_lookup(key: u64) -> u64 {
    if tag_of(key) != TAG_STR {
        return VAL_NIL;
    }
    let (p, l) = unsafe { str_bytes(key) };
    let name = unsafe { core::slice::from_raw_parts(p, l) };
    match name {
        b"len" => closure_val(&LUA_FN_STR_LEN),
        b"sub" => closure_val(&LUA_FN_STR_SUB),
        b"byte" => closure_val(&LUA_FN_STR_BYTE),
        b"char" => closure_val(&LUA_FN_STR_CHAR),
        b"rep" => closure_val(&LUA_FN_STR_REP),
        b"format" => closure_val(&LUA_FN_STR_FORMAT),
        _ => VAL_NIL,
    }
}

unsafe fn set_field(tbl: u64, name: &[u8], val: u64) {
    let mark = unsafe { gc::root_mark() };
    unsafe {
        gc::root_push(tbl);
        gc::root_push(val);
        let k = alloc_str_bytes(name.as_ptr(), name.len());
        rt_tbl_set(*mark, k, *mark.add(1));
        gc::root_restore(mark);
    }
}

unsafe fn populate_entries(tbl: u64, entries: &[(&[u8], &'static StaticClosure)]) {
    let mark = unsafe { gc::root_mark() };
    unsafe { gc::root_push(tbl) };
    let mut i = 0;
    while i < entries.len() {
        let (name, sc) = unsafe { *entries.as_ptr().add(i) };
        unsafe { set_field(*mark, name, closure_val(sc)) };
        i += 1;
    }
    unsafe { gc::root_restore(mark) };
}

#[unsafe(no_mangle)]
pub extern "C" fn rt_stdlib_table(slot: usize) -> u64 {
    if slot >= gc::STDLIB_MOD_COUNT {
        return VAL_NIL;
    }
    let val = unsafe { *(&raw const gc::STDLIB_MODULES).cast::<u64>().add(slot) };
    if val != VAL_NIL {
        return val;
    }
    let tbl = unsafe { rt_tbl_new(0, MAX_LIB_FIELDS) };
    unsafe { *(&raw mut gc::STDLIB_MODULES).cast::<u64>().add(slot) = tbl };
    match slot {
        MOD_MATH => unsafe { fill_math_table(tbl) },
        MOD_TBL => unsafe { fill_tbl_table(tbl) },
        MOD_STR => unsafe { fill_str_table(tbl) },
        MOD_BIT => unsafe { fill_bit_table(tbl) },
        MOD_IO => unsafe { fill_io_table(tbl) },
        MOD_STDOUT => unsafe { fill_stdout_table(tbl) },
        _ => {}
    }
    unsafe { *(&raw const gc::STDLIB_MODULES).cast::<u64>().add(slot) }
}

pub fn math_table() -> u64 {
    rt_stdlib_table(MOD_MATH)
}

pub fn tbl_lib_table() -> u64 {
    rt_stdlib_table(MOD_TBL)
}

pub fn str_lib_table() -> u64 {
    rt_stdlib_table(MOD_STR)
}

pub fn bit_table() -> u64 {
    rt_stdlib_table(MOD_BIT)
}

pub fn io_table() -> u64 {
    rt_stdlib_table(MOD_IO)
}

pub fn io_stdout_table() -> u64 {
    rt_stdlib_table(MOD_STDOUT)
}

unsafe fn fill_math_table(tbl: u64) {
    let mark = unsafe { gc::root_mark() };
    unsafe {
        gc::root_push(tbl);
        populate_entries(
            *mark,
            &[
                (b"abs", &LUA_FN_MATH_ABS),
                (b"floor", &LUA_FN_MATH_FLOOR),
                (b"ceil", &LUA_FN_MATH_CEIL),
                (b"sqrt", &LUA_FN_MATH_SQRT),
                (b"sin", &LUA_FN_MATH_SIN),
                (b"cos", &LUA_FN_MATH_COS),
                (b"min", &LUA_FN_MATH_MIN),
                (b"max", &LUA_FN_MATH_MAX),
                (b"fmod", &LUA_FN_MATH_FMOD),
                (b"type", &LUA_FN_MATH_TYPE),
            ],
        );
        set_field(*mark, b"pi", core::f64::consts::PI.to_bits());
        set_field(*mark, b"huge", f64::INFINITY.to_bits());
        gc::root_restore(mark);
    }
}

unsafe fn fill_tbl_table(tbl: u64) {
    unsafe {
        populate_entries(
            tbl,
            &[
                (b"new", &LUA_FN_TBL_NEW),
                (b"insert", &LUA_FN_TBL_INSERT),
                (b"remove", &LUA_FN_TBL_REMOVE),
                (b"concat", &LUA_FN_TBL_CONCAT),
            ],
        );
    }
}

unsafe fn fill_str_table(tbl: u64) {
    unsafe {
        populate_entries(
            tbl,
            &[
                (b"len", &LUA_FN_STR_LEN),
                (b"sub", &LUA_FN_STR_SUB),
                (b"byte", &LUA_FN_STR_BYTE),
                (b"char", &LUA_FN_STR_CHAR),
                (b"rep", &LUA_FN_STR_REP),
                (b"format", &LUA_FN_STR_FORMAT),
            ],
        );
    }
}

unsafe fn fill_bit_table(tbl: u64) {
    unsafe {
        populate_entries(
            tbl,
            &[
                (b"band", &LUA_FN_BIT_BAND),
                (b"bor", &LUA_FN_BIT_BOR),
                (b"bxor", &LUA_FN_BIT_BXOR),
                (b"bnot", &LUA_FN_BIT_BNOT),
                (b"lshift", &LUA_FN_BIT_LSHIFT),
                (b"rshift", &LUA_FN_BIT_RSHIFT),
            ],
        );
    }
}

unsafe fn fill_io_table(tbl: u64) {
    let mark = unsafe { gc::root_mark() };
    unsafe {
        gc::root_push(tbl);
        populate_entries(*mark, &[(b"write", &LUA_FN_IO_WRITE), (b"flush", &LUA_FN_IO_FLUSH)]);
        let stdout = io_stdout_table();
        set_field(*mark, b"stdout", stdout);
        gc::root_restore(mark);
    }
}

unsafe fn fill_stdout_table(tbl: u64) {
    unsafe { populate_entries(tbl, &[(b"write", &LUA_FN_IO_WRITE), (b"flush", &LUA_FN_IO_FLUSH)]) };
}
