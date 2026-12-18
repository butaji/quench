//! The `string` library: the basic functions here, the patterns in `strmatch`, `string.format`
//! in `format`. The table is `string`; strings reach it through the string metatable's `__index`.

use super::args::{LibResult, check_bytes, int_arg, opt_bytes, int_opt};
use super::{arg_error, format, set_field_fn, strmatch};
use crate::value::{TAG_STR, Value};
use crate::vm::{Args, NativeFn, Vm};

/// The largest byte `string.char` takes.
const BYTE_MAX: i64 = u8::MAX as i64;
/// `string.byte` refuses slices this long (`INT_MAX` in C).
const SLICE_MAX: i64 = i32::MAX as i64;

pub(crate) const FUNCTIONS: &[(&str, NativeFn)] = &[
    ("len", len),
    ("sub", sub),
    ("byte", byte),
    ("char", char_fn),
    ("rep", rep),
    ("reverse", reverse),
    ("lower", lower),
    ("upper", upper),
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

fn len(vm: &mut Vm, a: Args) -> LibResult<usize> {
    let s = check_string(vm, a, 0, "string.len")?;
    let n = vm.int(bytes_of(vm, s).len() as i64);
    Ok(vm.ret(a, &[n]))
}

fn sub(vm: &mut Vm, a: Args) -> LibResult<usize> {
    let s = check_string(vm, a, 0, "string.sub")?;
    let total = bytes_of(vm, s).len();
    let first = start_pos(int_arg(vm, a, 1, "string.sub")?, total);
    let last = end_pos(int_opt(vm, a, 2, "string.sub", -1)?, total);
    let piece = if first <= last { bytes_of(vm, s)[first as usize - 1..last as usize].to_vec() } else { Vec::new() };
    let v = vm.string(&piece);
    Ok(vm.ret(a, &[v]))
}

fn byte(vm: &mut Vm, a: Args) -> LibResult<usize> {
    let s = check_string(vm, a, 0, "string.byte")?;
    let total = bytes_of(vm, s).len();
    let first = start_pos(int_opt(vm, a, 1, "string.byte", 1)?, total);
    let last = end_pos(int_opt(vm, a, 2, "string.byte", first)?, total);
    if first > last {
        return Ok(vm.ret(a, &[]));
    }
    if last - first >= SLICE_MAX {
        return Err(super::lib_error(vm, "string slice too long"));
    }
    let bytes = bytes_of(vm, s)[first as usize - 1..last as usize].to_vec();
    let values: Vec<Value> = bytes.iter().map(|&b| vm.int(i64::from(b))).collect();
    Ok(vm.ret(a, &values))
}

fn char_fn(vm: &mut Vm, a: Args) -> LibResult<usize> {
    let mut bytes = Vec::with_capacity(a.n);
    for i in 0..a.n {
        let c = int_arg(vm, a, i, "string.char")?;
        if !(0..=BYTE_MAX).contains(&c) {
            return Err(arg_error(vm, i, "string.char", "value out of range"));
        }
        bytes.push(c as u8);
    }
    let v = vm.string(&bytes);
    Ok(vm.ret(a, &[v]))
}

fn rep(vm: &mut Vm, a: Args) -> LibResult<usize> {
    let s = check_bytes(vm, a, 0, "string.rep")?;
    let n = int_arg(vm, a, 1, "string.rep")?;
    let sep = opt_bytes(vm, a, 2, "string.rep", b"")?;
    let out = match repeat(&s, &sep, n) {
        Some(out) => out,
        None => return Err(super::lib_error(vm, "resulting string too large")),
    };
    let v = vm.string(&out);
    Ok(vm.ret(a, &[v]))
}

/// `s` repeated `n` times with `sep` between; empty when `n` is not positive, `None` when the
/// result would be too large.
fn repeat(s: &[u8], sep: &[u8], n: i64) -> Option<Vec<u8>> {
    if n <= 0 {
        return Some(Vec::new());
    }
    let count = n as usize;
    let size = s.len().checked_mul(count)?.checked_add(sep.len().checked_mul(count - 1)?)?;
    if size >= isize::MAX as usize {
        return None;
    }
    let mut out = Vec::with_capacity(size);
    for k in 0..count {
        if k > 0 {
            out.extend_from_slice(sep);
        }
        out.extend_from_slice(s);
    }
    Some(out)
}

fn reverse(vm: &mut Vm, a: Args) -> LibResult<usize> {
    let mut s = check_bytes(vm, a, 0, "string.reverse")?;
    s.reverse();
    let v = vm.string(&s);
    Ok(vm.ret(a, &[v]))
}

fn lower(vm: &mut Vm, a: Args) -> LibResult<usize> {
    let mut s = check_bytes(vm, a, 0, "string.lower")?;
    s.make_ascii_lowercase();
    let v = vm.string(&s);
    Ok(vm.ret(a, &[v]))
}

fn upper(vm: &mut Vm, a: Args) -> LibResult<usize> {
    let mut s = check_bytes(vm, a, 0, "string.upper")?;
    s.make_ascii_uppercase();
    let v = vm.string(&s);
    Ok(vm.ret(a, &[v]))
}

#[cfg(test)]
mod tests;
