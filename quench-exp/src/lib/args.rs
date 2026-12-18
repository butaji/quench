//! Argument checks, as lauxlib's `luaL_check*`: a failure is the error value Lua raises for it.

use super::arg_error;
use crate::value::{TAG_FUNC, TAG_TABLE, Value};
use crate::vm::{Args, N, Vm, type_name};

pub type LibResult<T> = Result<T, Value>;

/// 2^63: floats at or past it (or below its negation) have no 64-bit integer value.
const INT_LIMIT: f64 = 9_223_372_036_854_775_808.0;

/// "f: bad argument #i (expected, got T)" for argument `i`, "no value" past the arguments.
pub fn type_error(vm: &mut Vm, a: Args, i: usize, f: &str, expected: &str) -> Value {
    let got = if i < a.n { type_name(vm.arg(a, i)) } else { "no value" };
    arg_error(vm, i, f, &format!("{expected} expected, got {got}"))
}

/// Argument `i`, which must be present.
pub fn check_any(vm: &mut Vm, a: Args, i: usize, f: &str) -> LibResult<Value> {
    if i < a.n {
        Ok(vm.arg(a, i))
    } else {
        Err(arg_error(vm, i, f, "value expected"))
    }
}

pub fn check_table(vm: &mut Vm, a: Args, i: usize, f: &str) -> LibResult<Value> {
    let v = vm.arg(a, i);
    if v.is(TAG_TABLE) { Ok(v) } else { Err(type_error(vm, a, i, f, "table")) }
}

pub fn check_function(vm: &mut Vm, a: Args, i: usize, f: &str) -> LibResult<Value> {
    let v = vm.arg(a, i);
    if v.is(TAG_FUNC) { Ok(v) } else { Err(type_error(vm, a, i, f, "function")) }
}

/// Argument `i` as an integer, which must be present (`luaL_checkinteger`): a number, or a
/// numeric string, with an exact integer value.
pub fn check_integer(vm: &mut Vm, a: Args, i: usize, f: &str) -> LibResult<i64> {
    let v = vm.arg(a, i);
    match Vm::to_number(v) {
        Some(N::I(n)) => Ok(n),
        Some(N::F(x)) if x.fract() == 0.0 && (-INT_LIMIT..INT_LIMIT).contains(&x) => Ok(x as i64),
        Some(N::F(_)) => Err(arg_error(vm, i, f, "number has no integer representation")),
        None => Err(type_error(vm, a, i, f, "number")),
    }
}

/// Argument `i` as an integer, or `default` when it is absent or nil (`luaL_optinteger`).
pub fn opt_integer(vm: &mut Vm, a: Args, i: usize, f: &str, default: i64) -> LibResult<i64> {
    if vm.arg(a, i).is_nil() { Ok(default) } else { check_integer(vm, a, i, f) }
}

/// Argument `i` as bytes: a string, or a number converted to its text (`luaL_checklstring`).
pub fn check_bytes(vm: &mut Vm, a: Args, i: usize, f: &str) -> LibResult<Vec<u8>> {
    let v = vm.arg(a, i);
    if Vm::number(v).is_some() {
        return Ok(vm.print_value(v));
    }
    if let Some(s) = vm.str_bytes(v) {
        return Ok(s.to_vec());
    }
    Err(type_error(vm, a, i, f, "string"))
}

/// Argument `i` as bytes, or `default` when it is absent or nil (`luaL_optlstring`).
pub fn opt_bytes(vm: &mut Vm, a: Args, i: usize, f: &str, default: &[u8]) -> LibResult<Vec<u8>> {
    if vm.arg(a, i).is_nil() { Ok(default.to_vec()) } else { check_bytes(vm, a, i, f) }
}
