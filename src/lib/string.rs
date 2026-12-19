//! The `string` library: the basic functions here, the patterns in `strmatch`, `string.format`
//! in `format`. The table is `string`; strings reach it through the string metatable's `__index`.

use super::args::{LibResult, check_bytes};
use super::{format, set_field_fn, strmatch};
use crate::value::{TAG_STR, Value};
use crate::vm::{Args, NativeFn, Vm};

pub(crate) const FUNCTIONS: &[(&str, NativeFn)] = &[
    ("format", format::format),
    ("find", strmatch::find),
    ("match", strmatch::matched),
    ("gmatch", strmatch::gmatch),
    ("gsub", strmatch::gsub),
];

/// `string` and its string metatable, into the globals.
pub fn open(vm: &mut Vm) {
    let lib = vm.table();
    for &(name, f) in FUNCTIONS {
        set_field_fn(vm, lib, name, f);
    }
    let meta = vm.table();
    let index = vm.string(b"__index");
    vm.set(meta, index, lib).expect("a fresh table takes string keys");
    vm.set_string_metatable(meta);
    vm.set_global("string", lib);
}

/// Argument `i` as a string value: a string as it is, a number as its text (`luaL_checklstring`).
pub fn check_string(vm: &mut Vm, a: Args, i: usize, f: &str) -> LibResult<Value> {
    let v = vm.arg(a, i);
    if v.is(TAG_STR) {
        return Ok(v);
    }
    let text = check_bytes(vm, a, i, f)?;
    Ok(vm.string(&text))
}

/// The bytes of a string value, borrowed from the VM.
pub fn bytes_of(vm: &Vm, s: Value) -> &[u8] {
    vm.str_bytes(s).unwrap_or(&[])
}

/// A relative start position (`posrelatI`): negative counts from the end, 0 and past-the-start
/// become 1.
pub fn start_pos(pos: i64, len: usize) -> i64 {
    let len = len as i64;
    if pos > 0 {
        pos
    } else if pos == 0 || pos < -len {
        1
    } else {
        len + pos + 1
    }
}

/// A relative end position (`getendpos`): clamped to the string.
pub fn end_pos(pos: i64, len: usize) -> i64 {
    let len = len as i64;
    if pos > len {
        len
    } else if pos >= 0 {
        pos
    } else if pos < -len {
        0
    } else {
        len + pos + 1
    }
}

#[cfg(test)]
mod tests;
