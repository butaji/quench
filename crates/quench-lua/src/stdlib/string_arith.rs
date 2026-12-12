//! Lua 5.4 string arithmetic coercion metamethods (`__add`, `__sub`, `__mul`, `__div`, `__idiv`, `__mod`, `__pow`, `__unm`).

use super::helpers::{LuaNum, check_arg, lookup_meta_field, opt_lua_num, raise_msg};
use quench_runtime::{NativeContext, RootId, RootedError, ValueType};

#[derive(Clone, Copy)]
enum StrArithOp {
    Add,
    Sub,
    Mul,
    Div,
    Idiv,
    Mod,
    Pow,
}

const STRING_ARITH_HOOKS: &[(&str, &str)] = &[
    ("__add", "\0host:qlua_str_mm_add"),
    ("__sub", "\0host:qlua_str_mm_sub"),
    ("__mul", "\0host:qlua_str_mm_mul"),
    ("__div", "\0host:qlua_str_mm_div"),
    ("__idiv", "\0host:qlua_str_mm_idiv"),
    ("__mod", "\0host:qlua_str_mm_mod"),
    ("__pow", "\0host:qlua_str_mm_pow"),
    ("__unm", "\0host:qlua_str_mm_unm"),
];

pub(super) fn install_string_arith_mt(
    cx: &mut NativeContext<'_>,
    globals: RootId,
    str_mt: RootId,
) -> Result<(), RootedError> {
    for &(mm_name, host_name) in STRING_ARITH_HOOKS {
        let kh = cx.string_rooted(host_name);
        let fv = cx.raw_get(globals, kh);
        let km = cx.string_rooted(mm_name);
        cx.raw_set(str_mt, km, fv)?;
    }
    Ok(())
}

pub(crate) fn host_str_add(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    str_arith_bin(cx, args, StrArithOp::Add, "__add")
}

pub(crate) fn host_str_sub(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    str_arith_bin(cx, args, StrArithOp::Sub, "__sub")
}

pub(crate) fn host_str_mul(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    str_arith_bin(cx, args, StrArithOp::Mul, "__mul")
}

pub(crate) fn host_str_div(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    str_arith_bin(cx, args, StrArithOp::Div, "__div")
}

pub(crate) fn host_str_idiv(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    str_arith_bin(cx, args, StrArithOp::Idiv, "__idiv")
}

pub(crate) fn host_str_mod(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    str_arith_bin(cx, args, StrArithOp::Mod, "__mod")
}

pub(crate) fn host_str_pow(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    str_arith_bin(cx, args, StrArithOp::Pow, "__pow")
}

pub(crate) fn host_str_unm(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let a = check_arg(args, cx, "__unm", 1)?;
    match opt_lua_num(cx, a)? {
        Some(LuaNum::Int(i)) => Ok(cx.exact_int64(i.wrapping_neg())),
        Some(LuaNum::Float(f)) => Ok(cx.float64(-f)),
        None => Err(raise_msg(
            cx,
            "attempt to perform arithmetic on a string value",
        )),
    }
}

fn str_arith_bin(
    cx: &mut NativeContext<'_>,
    args: &[RootId],
    op: StrArithOp,
    mm_name: &str,
) -> Result<RootId, RootedError> {
    let a = check_arg(args, cx, mm_name, 1)?;
    let b = check_arg(args, cx, mm_name, super::helpers::ARG_2)?;
    let (Some(na), Some(nb)) = (opt_lua_num(cx, a)?, opt_lua_num(cx, b)?) else {
        return try_other_meta(cx, a, b, mm_name);
    };
    if let (LuaNum::Int(x), LuaNum::Int(y)) = (na, nb)
        && let Some(res) = int_arith(cx, op, x, y)?
    {
        return Ok(res);
    }
    let fa = num_as_f64(na);
    let fb = num_as_f64(nb);
    Ok(cx.float64(float_arith(op, fa, fb)))
}

fn int_arith(
    cx: &mut NativeContext<'_>,
    op: StrArithOp,
    x: i64,
    y: i64,
) -> Result<Option<RootId>, RootedError> {
    let val = match op {
        StrArithOp::Add => x.wrapping_add(y),
        StrArithOp::Sub => x.wrapping_sub(y),
        StrArithOp::Mul => x.wrapping_mul(y),
        StrArithOp::Idiv => floor_div_i64(cx, x, y)?,
        StrArithOp::Mod => floor_mod_i64(cx, x, y)?,
        StrArithOp::Div | StrArithOp::Pow => return Ok(None),
    };
    Ok(Some(cx.exact_int64(val)))
}

fn floor_div_i64(cx: &mut NativeContext<'_>, x: i64, y: i64) -> Result<i64, RootedError> {
    if y == 0 {
        return Err(raise_msg(cx, "attempt to divide by zero"));
    }
    if x == i64::MIN && y == -1 {
        return Ok(i64::MIN);
    }
    let (q, r) = (x / y, x % y);
    Ok(q - i64::from(r != 0 && (r ^ y) < 0))
}

fn floor_mod_i64(cx: &mut NativeContext<'_>, x: i64, y: i64) -> Result<i64, RootedError> {
    if y == 0 {
        return Err(raise_msg(cx, "attempt to perform 'n%0'"));
    }
    if x == i64::MIN && y == -1 {
        return Ok(0);
    }
    let r = x % y;
    Ok(if r != 0 && (r ^ y) < 0 { r + y } else { r })
}

fn num_as_f64(n: LuaNum) -> f64 {
    match n {
        LuaNum::Int(i) => i as f64,
        LuaNum::Float(f) => f,
    }
}

fn float_arith(op: StrArithOp, fa: f64, fb: f64) -> f64 {
    match op {
        StrArithOp::Add => fa + fb,
        StrArithOp::Sub => fa - fb,
        StrArithOp::Mul => fa * fb,
        StrArithOp::Div => fa / fb,
        StrArithOp::Idiv => (fa / fb).floor(),
        StrArithOp::Pow => fa.powf(fb),
        StrArithOp::Mod => floor_mod_f64(fa, fb),
    }
}

fn floor_mod_f64(fa: f64, fb: f64) -> f64 {
    let mut r = fa % fb;
    if (r > 0.0 && fb < 0.0) || (r < 0.0 && fb > 0.0) {
        r += fb;
    }
    r
}

fn try_other_meta(
    cx: &mut NativeContext<'_>,
    a: RootId,
    b: RootId,
    mm_name: &str,
) -> Result<RootId, RootedError> {
    let undef = cx.undefined();
    if cx.value_type_rooted(b) != Some(ValueType::String)
        && let Some(hook) = lookup_meta_field(cx, b, mm_name)
    {
        return cx.call_rooted(hook, undef, &[a, b]);
    }
    if cx.value_type_rooted(a) != Some(ValueType::String)
        && let Some(hook) = lookup_meta_field(cx, a, mm_name)
    {
        return cx.call_rooted(hook, undef, &[a, b]);
    }
    Err(raise_msg(
        cx,
        "attempt to perform arithmetic on a string value",
    ))
}
