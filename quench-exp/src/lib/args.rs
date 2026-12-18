//! Argument readers and number conversions shared by the libraries: Lua 5.4's `luaL_check*`,
//! `luaL_opt*` and `lua_tointegerx` rules, and the error texts they raise.

use crate::lua::num::{convert, Num};
use crate::value::{Value, TAG_CONST, TAG_FUNC, TAG_INT, TAG_BIGINT, TAG_MIN, TAG_STR, TAG_TABLE};
use crate::vm::{Args, Vm};

/// 2^63: the first float past the integer range.
pub const TWO_POW_63: f64 = 9_223_372_036_854_775_808.0;

/// A float as an integer when it is integral and in range (`lua_numbertointeger` with the
/// integrality test Lua's `luaV_flttointns` makes).
pub fn float_to_int(f: f64) -> Option<i64> {
    if f.floor() == f && (-TWO_POW_63..TWO_POW_63).contains(&f) { Some(f as i64) } else { None }
}

/// The number `v` denotes, keeping a real integer an integer. A string converts as
/// `luaL_checknumber` does: to a float.
pub fn number_of(vm: &Vm, v: Value) -> Option<Num> {
    if v.is_float() {
        return Some(Num::Float(v.as_float()));
    }
    if let Some(i) = vm.int_of(v) {
        return Some(Num::Int(i));
    }
    Some(match convert(vm.str_bytes(v)?)? {
        Num::Int(i) => Num::Float(i as f64),
        Num::Float(f) => Num::Float(f),
    })
}

/// The integer `v` denotes (`lua_tointegerx`): integers, integral floats and numeric strings.
pub fn integer_of(vm: &Vm, v: Value) -> Option<i64> {
    if v.is_float() {
        return float_to_int(v.as_float());
    }
    if let Some(i) = vm.int_of(v) {
        return Some(i);
    }
    match convert(vm.str_bytes(v)?)? {
        Num::Int(i) => Some(i),
        Num::Float(f) => float_to_int(f),
    }
}

pub fn to_f64(n: Num) -> f64 {
    match n {
        Num::Int(i) => i as f64,
        Num::Float(f) => f,
    }
}

/// The Lua type name of `v`, as `luaL_typename` gives it.
pub fn type_name(v: Value) -> &'static str {
    match v.tag() {
        t if t < TAG_MIN => "number",
        TAG_INT | TAG_BIGINT => "number",
        TAG_STR => "string",
        TAG_TABLE => "table",
        TAG_FUNC => "function",
        TAG_CONST if v.is_nil() => "nil",
        TAG_CONST => "boolean",
        _ => "userdata",
    }
}

/// `bad argument #i to 'name' (msg)`, the message `luaL_argerror` raises. `i` is 0-based.
pub fn arg_error(vm: &mut Vm, i: usize, name: &str, msg: &str) -> Value {
    vm.string(format!("bad argument #{} to '{}' ({})", i + 1, name, msg).as_bytes())
}

/// The `expected, got` error for argument `i`, naming "no value" past the call's arguments.
pub fn type_error(vm: &mut Vm, a: Args, i: usize, name: &str, expected: &str) -> Value {
    let got = if i < a.n { type_name(vm.arg(a, i)) } else { "no value" };
    arg_error(vm, i, name, &format!("{expected} expected, got {got}"))
}

/// Argument `i` as a number (`luaL_checknumber`), or the error.
pub fn number_arg(vm: &mut Vm, a: Args, i: usize, name: &str) -> Result<Num, Value> {
    let v = vm.arg(a, i);
    match number_of(vm, v) {
        Some(n) => Ok(n),
        None => Err(type_error(vm, a, i, name, "number")),
    }
}

/// Argument `i` as a float (`luaL_checknumber`).
pub fn float_arg(vm: &mut Vm, a: Args, i: usize, name: &str) -> Result<f64, Value> {
    number_arg(vm, a, i, name).map(to_f64)
}

/// Argument `i` as a float, or `default` when it is absent or nil (`luaL_optnumber`).
pub fn float_opt(vm: &mut Vm, a: Args, i: usize, name: &str, default: f64) -> Result<f64, Value> {
    if vm.arg(a, i).is_nil() { Ok(default) } else { float_arg(vm, a, i, name) }
}

/// Argument `i` as an integer (`luaL_checkinteger`).
pub fn int_arg(vm: &mut Vm, a: Args, i: usize, name: &str) -> Result<i64, Value> {
    let v = vm.arg(a, i);
    if let Some(n) = integer_of(vm, v) {
        return Ok(n);
    }
    if number_of(vm, v).is_some() {
        return Err(arg_error(vm, i, name, "number has no integer representation"));
    }
    Err(type_error(vm, a, i, name, "number"))
}

/// Argument `i` as an integer, or `default` when it is absent or nil (`luaL_optinteger`).
pub fn int_opt(vm: &mut Vm, a: Args, i: usize, name: &str, default: i64) -> Result<i64, Value> {
    if vm.arg(a, i).is_nil() { Ok(default) } else { int_arg(vm, a, i, name) }
}

/// `a < b` on numbers with Lua's exact mixed integer/float comparison (`LTnum`).
pub fn num_lt(a: Num, b: Num) -> bool {
    match (a, b) {
        (Num::Int(x), Num::Int(y)) => x < y,
        (Num::Float(x), Num::Float(y)) => x < y,
        (Num::Int(i), Num::Float(f)) => int_lt_float(i, f),
        (Num::Float(f), Num::Int(i)) => float_lt_int(f, i),
    }
}

/// `i < f`: NaN compares false, and an integer below `ceil(f)` is below `f`.
fn int_lt_float(i: i64, f: f64) -> bool {
    if f.is_nan() || f >= TWO_POW_63 {
        return f >= TWO_POW_63;
    }
    if f < -TWO_POW_63 {
        return false;
    }
    i < f.ceil() as i64
}

/// `f < i`: NaN compares false, and `f` is below `i` exactly when `floor(f)` is.
fn float_lt_int(f: f64, i: i64) -> bool {
    if f.is_nan() || f >= TWO_POW_63 {
        return false;
    }
    if f < -TWO_POW_63 {
        return true;
    }
    (f.floor() as i64) < i
}
