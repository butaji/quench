//! Lua 5.4 math library (`math.*`) using exact 64-bit integer / float64 semantics.

use super::helpers::{
    ARG_2, LuaNum, alloc_lua_bytes, bad_arg, check_arg, float_as_exact_i64, opt_float_arg,
    opt_lua_num,
};
use quench_runtime::{NativeContext, RootId, RootedError, ValueType};

/// A random float keeps the generator's top `f64::MANTISSA_DIGITS` bits, as Lua's `I2d` does.
const PRNG_DISCARD_BITS: u32 = u64::BITS - f64::MANTISSA_DIGITS;
const PRNG_FLOAT_DIVISOR: f64 = (1_u64 << f64::MANTISSA_DIGITS) as f64;

/// Adds `math`'s constants to the library table.
pub(crate) fn install_math_constants(cx: &mut NativeContext<'_>, globals: RootId) -> Result<(), RootedError> {
    let math_k = cx.string_rooted("math");
    let tbl = cx.raw_get(globals, math_k);
    let pi_k = cx.string_rooted("pi");
    let pi_v = cx.float64(std::f64::consts::PI);
    cx.raw_set(tbl, pi_k, pi_v)?;
    let huge_k = cx.string_rooted("huge");
    let huge_v = cx.float64(f64::INFINITY);
    cx.raw_set(tbl, huge_k, huge_v)?;
    let max_k = cx.string_rooted("maxinteger");
    let max_v = cx.exact_int64(i64::MAX);
    cx.raw_set(tbl, max_k, max_v)?;
    let min_k = cx.string_rooted("mininteger");
    let min_v = cx.exact_int64(i64::MIN);
    cx.raw_set(tbl, min_k, min_v)
}

fn req_float(cx: &mut NativeContext<'_>, args: &[RootId], name: &str, idx: usize) -> Result<f64, RootedError> {
    let val = check_arg(args, cx, name, idx)?;
    opt_float_arg(cx, val)?.ok_or_else(|| bad_arg(cx, name, idx, "number expected"))
}

pub(crate) fn host_math_abs(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let val = check_arg(args, cx, "abs", 1)?;
    match opt_lua_num(cx, val)? {
        Some(LuaNum::Int(i)) => Ok(cx.exact_int64(i.wrapping_abs())),
        Some(LuaNum::Float(f)) => Ok(cx.float64(f.abs())),
        None => Err(bad_arg(cx, "abs", 1, "number expected")),
    }
}

pub(crate) fn host_math_floor(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    integral(cx, args, "floor", f64::floor)
}

pub(crate) fn host_math_ceil(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    integral(cx, args, "ceil", f64::ceil)
}

/// `math.floor` and `math.ceil`: an integer stays; a float rounds, an integer where it fits.
fn integral(cx: &mut NativeContext<'_>, args: &[RootId], name: &str, round: fn(f64) -> f64) -> Result<RootId, RootedError> {
    let val = check_arg(args, cx, name, 1)?;
    match opt_lua_num(cx, val)? {
        Some(LuaNum::Int(i)) => Ok(cx.exact_int64(i)),
        Some(LuaNum::Float(f)) => {
            let rounded = round(f);
            Ok(match float_as_exact_i64(rounded) {
                Some(i) => cx.exact_int64(i),
                None => cx.float64(rounded),
            })
        }
        None => Err(bad_arg(cx, name, 1, "number expected")),
    }
}

/// A function of one float argument and a float result.
macro_rules! float_unary {
    ($($host:ident: $name:literal => $op:ident),+ $(,)?) => {$(
        pub(crate) fn $host(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
            let v = req_float(cx, args, $name, 1)?.$op();
            Ok(cx.float64(v))
        }
    )+};
}

float_unary! {
    host_math_sqrt: "sqrt" => sqrt,
    host_math_sin: "sin" => sin,
    host_math_cos: "cos" => cos,
    host_math_tan: "tan" => tan,
    host_math_asin: "asin" => asin,
    host_math_acos: "acos" => acos,
    host_math_exp: "exp" => exp,
    host_math_deg: "deg" => to_degrees,
    host_math_rad: "rad" => to_radians,
}

pub(crate) fn host_math_atan(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let y = req_float(cx, args, "atan", 1)?;
    if args.len() >= ARG_2 && !matches!(cx.value_type_rooted(args[1]), None | Some(ValueType::Undefined | ValueType::Null)) {
        let x = req_float(cx, args, "atan", ARG_2)?;
        return Ok(cx.float64(y.atan2(x)));
    }
    Ok(cx.float64(y.atan()))
}

pub(crate) fn host_math_log(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let x = req_float(cx, args, "log", 1)?;
    if args.len() >= ARG_2 && !matches!(cx.value_type_rooted(args[1]), None | Some(ValueType::Undefined | ValueType::Null)) {
        let base = req_float(cx, args, "log", ARG_2)?;
        return Ok(cx.float64(x.ln() / base.ln()));
    }
    Ok(cx.float64(x.ln()))
}

pub(crate) fn host_math_fmod(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let a_arg = check_arg(args, cx, "fmod", 1)?;
    let a = opt_lua_num(cx, a_arg)?.ok_or_else(|| bad_arg(cx, "fmod", 1, "number expected"))?;
    let b_arg = check_arg(args, cx, "fmod", ARG_2)?;
    let b = opt_lua_num(cx, b_arg)?.ok_or_else(|| bad_arg(cx, "fmod", ARG_2, "number expected"))?;
    match (a, b) {
        (LuaNum::Int(x), LuaNum::Int(y)) => {
            if y == 0 {
                return Err(bad_arg(cx, "fmod", ARG_2, "zero"));
            }
            Ok(cx.exact_int64(x.wrapping_rem(y)))
        }
        _ => {
            let fx = match a { LuaNum::Int(x) => x as f64, LuaNum::Float(f) => f };
            let fy = match b { LuaNum::Int(y) => y as f64, LuaNum::Float(f) => f };
            Ok(cx.float64(fx % fy))
        }
    }
}

pub(crate) fn host_math_modf(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let val = check_arg(args, cx, "modf", 1)?;
    match opt_lua_num(cx, val)? {
        Some(LuaNum::Int(i)) => {
            let r1 = cx.exact_int64(i);
            let r2 = cx.float64(0.0);
            cx.return_multiple(&[r1, r2])
        }
        Some(LuaNum::Float(f)) => {
            let ip = f.trunc();
            let fp = if ip == f { 0.0 } else { f - ip };
            let r1 = match float_as_exact_i64(ip) {
                Some(i) => cx.exact_int64(i),
                None => cx.float64(ip),
            };
            let r2 = cx.float64(fp);
            cx.return_multiple(&[r1, r2])
        }
        None => Err(bad_arg(cx, "modf", 1, "number expected")),
    }
}

pub(crate) fn host_math_min(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    extremum(cx, args, "min", true)
}

pub(crate) fn host_math_max(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    extremum(cx, args, "max", false)
}

fn extremum(cx: &mut NativeContext<'_>, args: &[RootId], name: &str, pick_min: bool) -> Result<RootId, RootedError> {
    let mut best = check_arg(args, cx, name, 1)?;
    for &cand in &args[1..] {
        let take = if pick_min {
            cx.greater_than_rooted(best, cand)?
        } else {
            cx.greater_than_rooted(cand, best)?
        };
        if take {
            best = cand;
        }
    }
    Ok(best)
}

pub(crate) fn host_math_tointeger(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let val = check_arg(args, cx, "tointeger", 1)?;
    Ok(match super::helpers::to_lua_integer(cx, val) {
        Some(i) => cx.exact_int64(i),
        None => cx.undefined(),
    })
}

pub(crate) fn host_math_type(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let val = check_arg(args, cx, "type", 1)?;
    if cx.is_exact_integer(val) {
        return Ok(alloc_lua_bytes(cx, b"integer"));
    }
    if cx.value_type_rooted(val) == Some(ValueType::Number) {
        return Ok(alloc_lua_bytes(cx, b"float"));
    }
    Ok(cx.undefined())
}

pub(crate) fn host_math_ult(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let m = check_arg(args, cx, "ult", 1)?;
    let n = check_arg(args, cx, "ult", ARG_2)?;
    let mi = super::helpers::to_lua_integer(cx, m).ok_or_else(|| bad_arg(cx, "ult", 1, "integer expected"))?;
    let ni = super::helpers::to_lua_integer(cx, n).ok_or_else(|| bad_arg(cx, "ult", ARG_2, "integer expected"))?;
    Ok(cx.boolean((mi as u64) < (ni as u64)))
}

pub(crate) fn host_math_random(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let bits = super::next_prng(cx);
    if args.is_empty() {
        let u = ((bits >> PRNG_DISCARD_BITS) as f64) * (1.0 / PRNG_FLOAT_DIVISOR);
        return Ok(cx.float64(u));
    }
    let arg1 = super::helpers::to_lua_integer(cx, args[0]).ok_or_else(|| bad_arg(cx, "random", 1, "integer expected"))?;
    if args.len() == 1 {
        if arg1 == 0 {
            return Ok(cx.exact_int64(bits as i64));
        }
        if arg1 < 1 {
            return Err(bad_arg(cx, "random", 1, "interval is empty"));
        }
        let r = 1 + (bits % (arg1 as u64)) as i64;
        return Ok(cx.exact_int64(r));
    }
    let arg2 = super::helpers::to_lua_integer(cx, args[1]).ok_or_else(|| bad_arg(cx, "random", ARG_2, "integer expected"))?;
    if arg2 < arg1 {
        return Err(bad_arg(cx, "random", ARG_2, "interval is empty"));
    }
    let span = (arg2 as u128).wrapping_sub(arg1 as u128).wrapping_add(1);
    let r = (arg1 as i128 + ((bits as u128) % span) as i128) as i64;
    Ok(cx.exact_int64(r))
}

pub(crate) fn host_math_randomseed(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let s1 = args.first().copied().and_then(|v| super::helpers::to_lua_integer(cx, v)).unwrap_or(1) as u64;
    let s2 = args.get(1).copied().and_then(|v| super::helpers::to_lua_integer(cx, v)).unwrap_or(0) as u64;
    super::seed_prng(cx, s1, s2);
    let r1 = cx.exact_int64(s1 as i64);
    let r2 = cx.exact_int64(s2 as i64);
    cx.return_multiple(&[r1, r2])
}
