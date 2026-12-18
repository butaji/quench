//! Argument readers for the libraries: Lua 5.4's `luaL_check*` and `luaL_opt*` rules over the VM's
//! number conversions. Indices are 0-based; the VM's `arg_error` takes Lua's 1-based number.

use crate::value::{TAG_STR, Value};
use crate::vm::{Args, N, Vm, to_int, type_name};

/// `bad argument #i to 'name' (msg)` for the 0-based argument `i`.
pub fn arg_error(vm: &mut Vm, i: usize, name: &str, msg: &str) -> Value {
    vm.arg_error(i + 1, name, msg)
}

/// The `expected, got` error for argument `i`, naming "no value" past the call's arguments.
pub fn type_error(vm: &mut Vm, a: Args, i: usize, name: &str, expected: &str) -> Value {
    let got = if i < a.n { type_name(vm.arg(a, i)) } else { "no value" };
    arg_error(vm, i, name, &format!("{expected} expected, got {got}"))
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
