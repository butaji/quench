//! The `math` library (Lua 5.4's lmathlib.c): numbers, keeping integers where Lua keeps them.

use super::args::{
    arg_error, float_arg, float_opt, float_to_int, int_arg, integer_of, number_arg, num_lt,
    to_f64,
};
use super::{module, random, set_field};
use crate::lua::num::Num;
use crate::value::Value;
use crate::vm::{Args, NativeFn, Vm};

type Res = Result<usize, Value>;

const LOG2_BASE: f64 = 2.0;
const LOG10_BASE: f64 = 10.0;
/// The 0-based index of `fmod`'s divisor, where its `zero` error points.
const FMOD_DIVISOR: usize = 1;

const FUNCS: &[(&str, NativeFn)] = &[
    ("abs", abs),
    ("ceil", ceil),
    ("floor", floor),
    ("sqrt", sqrt),
    ("sin", sin),
    ("cos", cos),
    ("tan", tan),
    ("asin", asin),
    ("acos", acos),
    ("atan", atan),
    ("exp", exp),
    ("log", log),
    ("max", max),
    ("min", min),
    ("fmod", fmod),
    ("modf", modf),
    ("tointeger", tointeger),
    ("type", kind),
    ("ult", ult),
    ("random", random::random),
    ("randomseed", random::randomseed),
];

/// Installs the `math` table and seeds its generator from the clock, as Lua does at startup.
pub fn open(vm: &mut Vm) {
    let t = module(vm, "math", FUNCS);
    random::seed_from_clock();
    set_field(vm, t, "huge", Value::float(f64::INFINITY));
    set_field(vm, t, "pi", Value::float(std::f64::consts::PI));
    let max_int = vm.int(i64::MAX);
    set_field(vm, t, "maxinteger", max_int);
    let min_int = vm.int(i64::MIN);
    set_field(vm, t, "mininteger", min_int);
}

/// A number as Lua's `pushnumint`: an integer when the float has one in range, else a float.
fn int_or_float(vm: &mut Vm, f: f64) -> Value {
    match float_to_int(f) {
        Some(i) => vm.int(i),
        None => Value::float(f),
    }
}

fn number_value(vm: &mut Vm, n: Num) -> Value {
    match n {
        Num::Int(i) => vm.int(i),
        Num::Float(f) => Value::float(f),
    }
}

fn floor(vm: &mut Vm, a: Args) -> Res {
    let v = match number_arg(vm, a, 0, "math.floor")? {
        Num::Int(i) => vm.int(i),
        Num::Float(x) => int_or_float(vm, x.floor()),
    };
    Ok(vm.ret(a, &[v]))
}

fn ceil(vm: &mut Vm, a: Args) -> Res {
    let v = match number_arg(vm, a, 0, "math.ceil")? {
        Num::Int(i) => vm.int(i),
        Num::Float(x) => int_or_float(vm, x.ceil()),
    };
    Ok(vm.ret(a, &[v]))
}

fn abs(vm: &mut Vm, a: Args) -> Res {
    let raw = vm.arg(a, 0);
    let v = match vm.int_of(raw) {
        Some(i) => vm.int(i.wrapping_abs()),
        None => Value::float(float_arg(vm, a, 0, "math.abs")?.abs()),
    };
    Ok(vm.ret(a, &[v]))
}

macro_rules! float_unary {
    ($($name:ident => $op:expr;)*) => {$(
        fn $name(vm: &mut Vm, a: Args) -> Res {
            let x = float_arg(vm, a, 0, concat!("math.", stringify!($name)))?;
            Ok(vm.ret(a, &[Value::float(($op)(x))]))
        }
    )*};
}

float_unary! {
    sqrt => f64::sqrt;
    sin => f64::sin;
    cos => f64::cos;
    tan => f64::tan;
    asin => f64::asin;
    acos => f64::acos;
    exp => f64::exp;
}

fn atan(vm: &mut Vm, a: Args) -> Res {
    let y = float_arg(vm, a, 0, "math.atan")?;
    let x = float_opt(vm, a, 1, "math.atan", 1.0)?;
    Ok(vm.ret(a, &[Value::float(y.atan2(x))]))
}

fn log(vm: &mut Vm, a: Args) -> Res {
    let x = float_arg(vm, a, 0, "math.log")?;
    let r = if vm.arg(a, 1).is_nil() {
        x.ln()
    } else {
        let base = float_arg(vm, a, 1, "math.log")?;
        if base == LOG2_BASE {
            x.log2()
        } else if base == LOG10_BASE {
            x.log10()
        } else {
            x.ln() / base.ln()
        }
    };
    Ok(vm.ret(a, &[Value::float(r)]))
}

fn max(vm: &mut Vm, a: Args) -> Res {
    extremum(vm, a, "math.max", num_lt)
}

fn min(vm: &mut Vm, a: Args) -> Res {
    extremum(vm, a, "math.min", |best, x| num_lt(x, best))
}

/// The first argument that `replace` prefers over the best so far, compared as Lua does.
fn extremum(vm: &mut Vm, a: Args, name: &str, replace: fn(Num, Num) -> bool) -> Res {
    if a.n == 0 {
        return Err(arg_error(vm, 0, name, "value expected"));
    }
    let mut best = number_arg(vm, a, 0, name)?;
    for i in 1..a.n {
        let x = number_arg(vm, a, i, name)?;
        if replace(best, x) {
            best = x;
        }
    }
    let v = number_value(vm, best);
    Ok(vm.ret(a, &[v]))
}

fn fmod(vm: &mut Vm, a: Args) -> Res {
    let x = number_arg(vm, a, 0, "math.fmod")?;
    let d = number_arg(vm, a, 1, "math.fmod")?;
    let v = match (x, d) {
        (Num::Int(m), Num::Int(d)) => int_fmod(vm, m, d)?,
        _ => Value::float(to_f64(x) % to_f64(d)),
    };
    Ok(vm.ret(a, &[v]))
}

/// Integer remainder truncated toward zero; `d == -1` is 0 (no overflow on the minimum).
fn int_fmod(vm: &mut Vm, m: i64, d: i64) -> Result<Value, Value> {
    match d {
        0 => Err(arg_error(vm, FMOD_DIVISOR, "math.fmod", "zero")),
        -1 => Ok(vm.int(0)),
        _ => Ok(vm.int(m % d)),
    }
}

fn modf(vm: &mut Vm, a: Args) -> Res {
    let raw = vm.arg(a, 0);
    let (ip, frac) = match vm.int_of(raw) {
        Some(i) => (vm.int(i), Value::float(0.0)),
        None => {
            let x = float_arg(vm, a, 0, "math.modf")?;
            let ip = if x < 0.0 { x.ceil() } else { x.floor() };
            let frac = if x == ip { 0.0 } else { x - ip };
            (int_or_float(vm, ip), Value::float(frac))
        }
    };
    Ok(vm.ret(a, &[ip, frac]))
}

fn tointeger(vm: &mut Vm, a: Args) -> Res {
    let raw = vm.arg(a, 0);
    let v = match integer_of(vm, raw) {
        Some(i) => vm.int(i),
        None if a.n == 0 => return Err(arg_error(vm, 0, "math.tointeger", "value expected")),
        None => Value::NIL,
    };
    Ok(vm.ret(a, &[v]))
}

fn kind(vm: &mut Vm, a: Args) -> Res {
    if a.n == 0 {
        return Err(arg_error(vm, 0, "math.type", "value expected"));
    }
    let raw = vm.arg(a, 0);
    let v = if raw.is_float() {
        vm.string(b"float")
    } else if vm.int_of(raw).is_some() {
        vm.string(b"integer")
    } else {
        Value::NIL
    };
    Ok(vm.ret(a, &[v]))
}

fn ult(vm: &mut Vm, a: Args) -> Res {
    let x = int_arg(vm, a, 0, "math.ult")?;
    let y = int_arg(vm, a, 1, "math.ult")?;
    Ok(vm.ret(a, &[Value::bool((x as u64) < (y as u64))]))
}
