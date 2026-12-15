//! Lua 5.4 string arithmetic coercion metamethods (`__add`, `__sub`, `__mul`, `__div`, `__idiv`, `__mod`, `__pow`, `__unm`).

use super::helpers::{LuaNum, check_arg, lookup_meta_field, opt_lua_num, raise_msg};
use quench_runtime::{MetaHook, NativeContext, RootId, RootedError, ValueType};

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

impl StrArithOp {
    /// The metamethod hook this operator is looked up under on the other operand.
    const fn hook(self) -> MetaHook {
        match self {
            Self::Add => MetaHook::Add,
            Self::Sub => MetaHook::Sub,
            Self::Mul => MetaHook::Mul,
            Self::Div => MetaHook::Div,
            Self::Idiv => MetaHook::FloorDiv,
            Self::Mod => MetaHook::Mod,
            Self::Pow => MetaHook::Pow,
        }
    }

    /// The metamethod field name, for argument errors.
    const fn meta_name(self) -> &'static str {
        match self {
            Self::Add => "__add",
            Self::Sub => "__sub",
            Self::Mul => "__mul",
            Self::Div => "__div",
            Self::Idiv => "__idiv",
            Self::Mod => "__mod",
            Self::Pow => "__pow",
        }
    }
}

pub(crate) fn host_str_add(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    str_arith_bin(cx, args, StrArithOp::Add)
}

pub(crate) fn host_str_sub(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    str_arith_bin(cx, args, StrArithOp::Sub)
}

pub(crate) fn host_str_mul(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    str_arith_bin(cx, args, StrArithOp::Mul)
}

pub(crate) fn host_str_div(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    str_arith_bin(cx, args, StrArithOp::Div)
}

pub(crate) fn host_str_idiv(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    str_arith_bin(cx, args, StrArithOp::Idiv)
}

pub(crate) fn host_str_mod(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    str_arith_bin(cx, args, StrArithOp::Mod)
}

pub(crate) fn host_str_pow(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    str_arith_bin(cx, args, StrArithOp::Pow)
}

pub(crate) fn host_str_unm(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let a = check_arg(args, cx, "__unm", 1)?;
    match opt_lua_num(cx, a)? {
        Some(LuaNum::Int(i)) => Ok(cx.exact_int64(i.wrapping_neg())),
        Some(LuaNum::Float(f)) => Ok(cx.float64(-f)),
        None => Err(raise_msg(cx, "attempt to perform arithmetic on a string value")),
    }
}

fn str_arith_bin(
    cx: &mut NativeContext<'_>,
    args: &[RootId],
    op: StrArithOp,
) -> Result<RootId, RootedError> {
    let mm_name = op.meta_name();
    let a = check_arg(args, cx, mm_name, 1)?;
    let b = check_arg(args, cx, mm_name, super::helpers::ARG_2)?;
    let (Some(na), Some(nb)) = (opt_lua_num(cx, a)?, opt_lua_num(cx, b)?) else {
        return try_other_meta(cx, a, b, op.hook());
    };
    if let (LuaNum::Int(x), LuaNum::Int(y)) = (na, nb)
        && let Some(res) = int_arith(cx, op, x, y)?
    {
        return Ok(res);
    }
    let fa = na.float();
    let fb = nb.float();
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
    hook: MetaHook,
) -> Result<RootId, RootedError> {
    let undef = cx.undefined();
    if cx.value_type_rooted(b) != Some(ValueType::String)
        && let Some(hook) = lookup_meta_field(cx, b, hook)
    {
        return cx.call_rooted(hook, undef, &[a, b]);
    }
    if cx.value_type_rooted(a) != Some(ValueType::String)
        && let Some(hook) = lookup_meta_field(cx, a, hook)
    {
        return cx.call_rooted(hook, undef, &[a, b]);
    }
    Err(raise_msg(cx, "attempt to perform arithmetic on a string value"))
}
