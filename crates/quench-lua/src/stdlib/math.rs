//! Lua 5.4 math library (`math.*`) using exact 64-bit integer / float64 semantics.

use super::helpers::{
    ARG_2, LuaNum, alloc_lua_bytes, bad_arg, check_arg, float_as_exact_i64, opt_float_arg,
    opt_lua_num,
};
use quench_runtime::{NativeContext, RootId, RootedError, ValueType};

const PRNG_DISCARD_BITS: u32 = 11;
const PRNG_FLOAT_DIVISOR: f64 = (1_u64 << 53) as f64;
const MATH_FUNCS: &[(&str, &str)] = &[
    ("abs", "\0host:qlua_math_abs"),
    ("acos", "\0host:qlua_math_acos"),
    ("asin", "\0host:qlua_math_asin"),
    ("atan", "\0host:qlua_math_atan"),
    ("ceil", "\0host:qlua_math_ceil"),
    ("cos", "\0host:qlua_math_cos"),
    ("deg", "\0host:qlua_math_deg"),
    ("exp", "\0host:qlua_math_exp"),
    ("floor", "\0host:qlua_math_floor"),
    ("fmod", "\0host:qlua_math_fmod"),
    ("log", "\0host:qlua_math_log"),
    ("max", "\0host:qlua_math_max"),
    ("min", "\0host:qlua_math_min"),
    ("modf", "\0host:qlua_math_modf"),
    ("rad", "\0host:qlua_math_rad"),
    ("random", "\0host:qlua_math_random"),
    ("randomseed", "\0host:qlua_math_randomseed"),
    ("sin", "\0host:qlua_math_sin"),
    ("sqrt", "\0host:qlua_math_sqrt"),
    ("tan", "\0host:qlua_math_tan"),
    ("tointeger", "\0host:qlua_math_tointeger"),
    ("type", "\0host:qlua_math_type"),
    ("ult", "\0host:qlua_math_ult"),
];

pub(crate) fn install_math(cx: &mut NativeContext<'_>, globals: RootId) -> Result<(), RootedError> {
    let tbl = cx.create_bare_object();
    for &(pub_name, host_name) in MATH_FUNCS {
        let k_h = cx.string_rooted(host_name);
        let f_val = cx.raw_get(globals, k_h);
        let k_p = cx.string_rooted(pub_name);
        cx.raw_set(tbl, k_p, f_val)?;
    }
    install_math_constants(cx, tbl)?;
    let math_k = cx.string_rooted("math");
    cx.raw_set(globals, math_k, tbl)
}

fn install_math_constants(cx: &mut NativeContext<'_>, tbl: RootId) -> Result<(), RootedError> {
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

fn req_float(
    cx: &mut NativeContext<'_>,
    args: &[RootId],
    name: &str,
    idx: usize,
) -> Result<f64, RootedError> {
    let val = check_arg(args, cx, name, idx)?;
    opt_float_arg(cx, val)?.ok_or_else(|| bad_arg(cx, name, idx, "number expected"))
}

pub(crate) fn host_math_abs(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let val = check_arg(args, cx, "abs", 1)?;
    match opt_lua_num(cx, val)? {
        Some(LuaNum::Int(i)) => Ok(cx.exact_int64(i.wrapping_abs())),
        Some(LuaNum::Float(f)) => Ok(cx.float64(f.abs())),
        None => Err(bad_arg(cx, "abs", 1, "number expected")),
    }
}

pub(crate) fn host_math_floor(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let val = check_arg(args, cx, "floor", 1)?;
    match opt_lua_num(cx, val)? {
        Some(LuaNum::Int(i)) => Ok(cx.exact_int64(i)),
        Some(LuaNum::Float(f)) => {
            let floored = f.floor();
            Ok(match float_as_exact_i64(floored) {
                Some(i) => cx.exact_int64(i),
                None => cx.float64(floored),
            })
        }
        None => Err(bad_arg(cx, "floor", 1, "number expected")),
    }
}

pub(crate) fn host_math_ceil(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let val = check_arg(args, cx, "ceil", 1)?;
    match opt_lua_num(cx, val)? {
        Some(LuaNum::Int(i)) => Ok(cx.exact_int64(i)),
        Some(LuaNum::Float(f)) => {
            let ceiled = f.ceil();
            Ok(match float_as_exact_i64(ceiled) {
                Some(i) => cx.exact_int64(i),
                None => cx.float64(ceiled),
            })
        }
        None => Err(bad_arg(cx, "ceil", 1, "number expected")),
    }
}

pub(crate) fn host_math_sqrt(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let v = req_float(cx, args, "sqrt", 1)?.sqrt();
    Ok(cx.float64(v))
}

pub(crate) fn host_math_sin(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let v = req_float(cx, args, "sin", 1)?.sin();
    Ok(cx.float64(v))
}

pub(crate) fn host_math_cos(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let v = req_float(cx, args, "cos", 1)?.cos();
    Ok(cx.float64(v))
}

pub(crate) fn host_math_tan(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let v = req_float(cx, args, "tan", 1)?.tan();
    Ok(cx.float64(v))
}

pub(crate) fn host_math_asin(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let v = req_float(cx, args, "asin", 1)?.asin();
    Ok(cx.float64(v))
}

pub(crate) fn host_math_acos(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let v = req_float(cx, args, "acos", 1)?.acos();
    Ok(cx.float64(v))
}

pub(crate) fn host_math_atan(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let y = req_float(cx, args, "atan", 1)?;
    if args.len() >= ARG_2
        && !matches!(
            cx.value_type_rooted(args[1]),
            None | Some(ValueType::Undefined | ValueType::Null)
        )
    {
        let x = req_float(cx, args, "atan", ARG_2)?;
        return Ok(cx.float64(y.atan2(x)));
    }
    Ok(cx.float64(y.atan()))
}

pub(crate) fn host_math_exp(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let v = req_float(cx, args, "exp", 1)?.exp();
    Ok(cx.float64(v))
}

pub(crate) fn host_math_log(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let x = req_float(cx, args, "log", 1)?;
    if args.len() >= ARG_2
        && !matches!(
            cx.value_type_rooted(args[1]),
            None | Some(ValueType::Undefined | ValueType::Null)
        )
    {
        let base = req_float(cx, args, "log", ARG_2)?;
        return Ok(cx.float64(x.ln() / base.ln()));
    }
    Ok(cx.float64(x.ln()))
}

pub(crate) fn host_math_deg(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let v = req_float(cx, args, "deg", 1)?.to_degrees();
    Ok(cx.float64(v))
}

pub(crate) fn host_math_rad(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let v = req_float(cx, args, "rad", 1)?.to_radians();
    Ok(cx.float64(v))
}

pub(crate) fn host_math_fmod(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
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
            let fx = match a {
                LuaNum::Int(x) => x as f64,
                LuaNum::Float(f) => f,
            };
            let fy = match b {
                LuaNum::Int(y) => y as f64,
                LuaNum::Float(f) => f,
            };
            Ok(cx.float64(fx % fy))
        }
    }
}

pub(crate) fn host_math_modf(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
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

pub(crate) fn host_math_min(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    extremum(cx, args, "min", true)
}

pub(crate) fn host_math_max(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    extremum(cx, args, "max", false)
}

fn extremum(
    cx: &mut NativeContext<'_>,
    args: &[RootId],
    name: &str,
    pick_min: bool,
) -> Result<RootId, RootedError> {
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

pub(crate) fn host_math_tointeger(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let val = check_arg(args, cx, "tointeger", 1)?;
    Ok(match super::helpers::to_lua_integer(cx, val) {
        Some(i) => cx.exact_int64(i),
        None => cx.undefined(),
    })
}

pub(crate) fn host_math_type(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let val = check_arg(args, cx, "type", 1)?;
    if cx.is_exact_integer(val) {
        return Ok(alloc_lua_bytes(cx, b"integer"));
    }
    if cx.value_type_rooted(val) == Some(ValueType::Number) {
        return Ok(alloc_lua_bytes(cx, b"float"));
    }
    Ok(cx.undefined())
}

pub(crate) fn host_math_ult(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let m = check_arg(args, cx, "ult", 1)?;
    let n = check_arg(args, cx, "ult", ARG_2)?;
    let mi = super::helpers::to_lua_integer(cx, m)
        .ok_or_else(|| bad_arg(cx, "ult", 1, "integer expected"))?;
    let ni = super::helpers::to_lua_integer(cx, n)
        .ok_or_else(|| bad_arg(cx, "ult", ARG_2, "integer expected"))?;
    Ok(cx.boolean((mi as u64) < (ni as u64)))
}

pub(crate) fn host_math_random(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let bits = super::next_prng(cx);
    if args.is_empty() {
        let u = ((bits >> PRNG_DISCARD_BITS) as f64) * (1.0 / PRNG_FLOAT_DIVISOR);
        return Ok(cx.float64(u));
    }
    let arg1 = super::helpers::to_lua_integer(cx, args[0])
        .ok_or_else(|| bad_arg(cx, "random", 1, "integer expected"))?;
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
    let arg2 = super::helpers::to_lua_integer(cx, args[1])
        .ok_or_else(|| bad_arg(cx, "random", ARG_2, "integer expected"))?;
    if arg2 < arg1 {
        return Err(bad_arg(cx, "random", ARG_2, "interval is empty"));
    }
    let span = (arg2 as u128).wrapping_sub(arg1 as u128).wrapping_add(1);
    let r = (arg1 as i128 + ((bits as u128) % span) as i128) as i64;
    Ok(cx.exact_int64(r))
}

pub(crate) fn host_math_randomseed(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let s1 = args
        .first()
        .copied()
        .and_then(|v| super::helpers::to_lua_integer(cx, v))
        .unwrap_or(1) as u64;
    let s2 = args
        .get(1)
        .copied()
        .and_then(|v| super::helpers::to_lua_integer(cx, v))
        .unwrap_or(0) as u64;
    super::seed_prng(cx, s1, s2);
    let r1 = cx.exact_int64(s1 as i64);
    let r2 = cx.exact_int64(s2 as i64);
    cx.return_multiple(&[r1, r2])
}
