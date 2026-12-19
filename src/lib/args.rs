//! Argument checks, as lauxlib's `luaL_check*`: a failure is the error value Lua raises for it.

pub use super::arg_error;
use crate::value::{TAG_FUNC, TAG_STR, TAG_TABLE, Value};
use crate::vm::{Args, N, Vm, to_int, type_name};

pub type LibResult<T> = Result<T, Value>;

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

/// The number `v` denotes as a library argument: an integer stays one, and a string converts to
/// a float (`luaL_checknumber`).
pub fn number_of(v: Value) -> Option<N> {
    if v.is(TAG_STR) { Vm::to_number(v).map(|n| N::F(n.float())) } else { Vm::number(v) }
}

/// Argument `i` as a number (`luaL_checknumber`), or the error.
pub fn number_arg(vm: &mut Vm, a: Args, i: usize, name: &str) -> Result<N, Value> {
    match number_of(vm.arg(a, i)) {
        Some(n) => Ok(n),
        None => Err(type_error(vm, a, i, name, "number")),
    }
}

/// Argument `i` as a float (`luaL_checknumber`).
pub fn float_arg(vm: &mut Vm, a: Args, i: usize, name: &str) -> Result<f64, Value> {
    number_arg(vm, a, i, name).map(|n| n.float())
}

/// Argument `i` as a float, or `default` when it is absent or nil (`luaL_optnumber`).
pub fn float_opt(vm: &mut Vm, a: Args, i: usize, name: &str, default: f64) -> Result<f64, Value> {
    if vm.arg(a, i).is_nil() { Ok(default) } else { float_arg(vm, a, i, name) }
}

/// Argument `i` as an integer (`luaL_checkinteger`): integers, integral floats, numeric strings.
pub fn int_arg(vm: &mut Vm, a: Args, i: usize, name: &str) -> Result<i64, Value> {
    let v = vm.arg(a, i);
    if let Some(n) = to_int(v) {
        return Ok(n);
    }
    if Vm::to_number(v).is_some() {
        return Err(arg_error(vm, i, name, "number has no integer representation"));
    }
    Err(type_error(vm, a, i, name, "number"))
}

/// Argument `i` as an integer, or `default` when it is absent or nil (`luaL_optinteger`).
pub fn int_opt(vm: &mut Vm, a: Args, i: usize, name: &str, default: i64) -> Result<i64, Value> {
    if vm.arg(a, i).is_nil() { Ok(default) } else { int_arg(vm, a, i, name) }
}
