//! Number primitives: classification, coercion and the float functions of libm.

use super::{Res, arg, int};
use crate::value::{TAG_BIGINT, Value};
use crate::vm::{N, Vm};

/// `(integer? v)`: `v` is an integer, unboxed or not.
#[inline(always)]
pub fn is_integer(_vm: &mut Vm, a: &[Value]) -> Res {
    let v = arg(a, 0);
    Ok(Value::bool(v.is_int() || v.is(TAG_BIGINT)))
}

#[inline(always)]
pub fn is_float(_vm: &mut Vm, a: &[Value]) -> Res {
    Ok(Value::bool(arg(a, 0).is_float()))
}

fn number_value(vm: &mut Vm, n: N) -> Value {
    match n {
        N::I(i) => vm.int(i),
        N::F(f) => Value::float(f),
    }
}

/// `(to-num v)`: the number `luaL_checknumber` takes `v` for (a numeric string is a float), or nil.
pub fn to_num(vm: &mut Vm, a: &[Value]) -> Res {
    let v = arg(a, 0);
    match crate::lib::args::number_of(v) {
        Some(n) => Ok(number_value(vm, n)),
        None => Ok(Value::NIL),
    }
}

/// `(to-int v)`: the integer `luaL_checkinteger` takes `v` for (integral floats and numeric
/// strings too), or nil.
pub fn to_int(vm: &mut Vm, a: &[Value]) -> Res {
    match crate::vm::to_int(arg(a, 0)) {
        Some(i) => Ok(vm.int(i)),
        None => Ok(Value::NIL),
    }
}

/// `(float->int f)`: the integer `f` equals, or nil.
pub fn float_to_int(vm: &mut Vm, a: &[Value]) -> Res {
    match crate::vm::float_to_int(float(a, 0)) {
        Some(i) => Ok(vm.int(i)),
        None => Ok(Value::NIL),
    }
}

/// Argument `i` as a float: an integer converts, as the library's checks left it.
#[inline(always)]
fn float(a: &[Value], i: usize) -> f64 {
    let v = arg(a, i);
    if v.is_float() { v.as_float() } else { integer_float(v) }
}

#[inline(never)]
fn integer_float(v: Value) -> f64 {
    Vm::number(v).map_or(f64::NAN, N::float)
}

/// The first float that is not an `i64`.
const TWO_63: f64 = 9_223_372_036_854_775_808.0;

/// `(float-floor x)`: the floor of the float `x` as an integer when it fits, else the float.
#[inline(always)]
pub fn float_floor(vm: &mut Vm, a: &[Value]) -> Res {
    let x = float(a, 0);
    if !(-TWO_63..TWO_63).contains(&x) {
        return Ok(Value::float(x));
    }
    let t = x as i64;
    Ok(vm.int(t - i64::from((t as f64) > x)))
}

/// `(float-ceil x)`: as `float-floor`, rounding up.
#[inline(always)]
pub fn float_ceil(vm: &mut Vm, a: &[Value]) -> Res {
    let x = float(a, 0);
    if !(-TWO_63..TWO_63).contains(&x) {
        return Ok(Value::float(x));
    }
    let t = x as i64;
    Ok(vm.int(t + i64::from((t as f64) < x)))
}

macro_rules! float_fns {
    ($($name:ident => $f:expr;)*) => {$(
        pub fn $name(_vm: &mut Vm, a: &[Value]) -> Res {
            Ok(Value::float(($f)(float(a, 0))))
        }
    )*};
}

float_fns! {
    ftrunc => f64::trunc;
    fsqrt => f64::sqrt;
    fsin => f64::sin;
    fcos => f64::cos;
    ftan => f64::tan;
    fasin => f64::asin;
    facos => f64::acos;
    fexp => f64::exp;
    fln => f64::ln;
    flog2 => f64::log2;
    flog10 => f64::log10;
    fabs => f64::abs;
}

pub fn fatan2(_vm: &mut Vm, a: &[Value]) -> Res {
    Ok(Value::float(float(a, 0).atan2(float(a, 1))))
}

/// `(frem x y)`: C's `fmod`.
pub fn frem(_vm: &mut Vm, a: &[Value]) -> Res {
    Ok(Value::float(float(a, 0) % float(a, 1)))
}

/// `(trunc-rem m d)`: the integer remainder truncated toward zero (`d` is neither 0 nor -1).
pub fn trunc_rem(vm: &mut Vm, a: &[Value]) -> Res {
    let (m, d) = (int(vm, a, 0), int(vm, a, 1));
    Ok(vm.int(m % d))
}

/// `(ult m n)`: `m < n` as unsigned integers.
pub fn ult(vm: &mut Vm, a: &[Value]) -> Res {
    Ok(Value::bool((int(vm, a, 0) as u64) < (int(vm, a, 1) as u64)))
}
