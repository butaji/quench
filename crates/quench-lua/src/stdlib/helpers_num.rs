//! Lua 5.4 numeric string parsing and numeric `for` preparation helper.

use super::helpers::{I64_BOUND_F64, I64_MIN_F64, LuaNum, opt_lua_num, raise_msg};
use quench_runtime::{NativeContext, RootId, RootedError};

const LUA_HEX_RADIX: u32 = 16;
const HEX_RADIX_F64: f64 = 16.0;
const HEX_EXP_BASE_F64: f64 = 2.0;
const HEX_ALPHA_DIGIT_OFFSET: u8 = 10;
const FOR_MODE_SKIP: i64 = 0;
const FOR_MODE_ASC: i64 = 1;
const FOR_MODE_DESC: i64 = -1;
const FOR_MODE_REM: i64 = 2;
const FOR_PREP_STEP_ARG_IDX: usize = 2;

pub(crate) fn parse_lua_number_str(s: &str) -> Option<LuaNum> {
    if s.is_empty() {
        return None;
    }
    let (neg, body) = if let Some(rest) = s.strip_prefix('-') {
        (true, rest)
    } else if let Some(rest) = s.strip_prefix('+') {
        (false, rest)
    } else {
        (false, s)
    };
    if let Some(hex) = body.strip_prefix("0x").or_else(|| body.strip_prefix("0X")) {
        return parse_hex_string_num(neg, hex);
    }
    if !body.contains(['.', 'e', 'E'])
        && !body.bytes().any(|b| b.is_ascii_whitespace())
        && let Ok(raw) = s.parse::<i64>()
    {
        return Some(LuaNum::Int(raw));
    }
    s.parse::<f64>()
        .ok()
        .filter(|_| !s.contains("nan"))
        .map(LuaNum::Float)
}

fn parse_hex_string_num(neg: bool, hex: &str) -> Option<LuaNum> {
    if !hex.contains(['.', 'p', 'P'])
        && let Ok(u) = u64::from_str_radix(hex, LUA_HEX_RADIX)
    {
        let v = if neg {
            (u as i64).wrapping_neg()
        } else {
            u as i64
        };
        return Some(LuaNum::Int(v));
    }
    let (sig_part, exp) = split_hex_exp(hex)?;
    let (int_s, frac_s) = sig_part.split_once('.').unwrap_or((sig_part, ""));
    if int_s.is_empty() && frac_s.is_empty() {
        return None;
    }
    let mut acc = 0.0_f64;
    for b in int_s.bytes() {
        acc = acc * HEX_RADIX_F64 + f64::from(hex_val(b)?);
    }
    let mut scale = 1.0_f64 / HEX_RADIX_F64;
    for b in frac_s.bytes() {
        acc += f64::from(hex_val(b)?) * scale;
        scale /= HEX_RADIX_F64;
    }
    let scaled = acc * HEX_EXP_BASE_F64.powi(exp);
    Some(LuaNum::Float(if neg { -scaled } else { scaled }))
}

fn split_hex_exp(hex: &str) -> Option<(&str, i32)> {
    let Some(pos) = hex.find(['p', 'P']) else {
        return Some((hex, 0));
    };
    let exp_s = &hex[pos + 1..];
    if exp_s.is_empty() {
        return None;
    }
    let exp = exp_s.parse::<i32>().ok()?;
    Some((&hex[..pos], exp))
}

fn hex_val(b: u8) -> Option<u8> {
    Some(match b {
        b'0'..=b'9' => b - b'0',
        b'a'..=b'f' => b - b'a' + HEX_ALPHA_DIGIT_OFFSET,
        b'A'..=b'F' => b - b'A' + HEX_ALPHA_DIGIT_OFFSET,
        _ => return None,
    })
}

pub(crate) fn host_for_prep(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let init = opt_lua_num(cx, args[0])?
        .ok_or_else(|| raise_msg(cx, "bad 'for' initial value (number expected)"))?;
    let limit = opt_lua_num(cx, args[1])?
        .ok_or_else(|| raise_msg(cx, "bad 'for' limit (number expected)"))?;
    let step = opt_lua_num(cx, args[FOR_PREP_STEP_ARG_IDX])?
        .ok_or_else(|| raise_msg(cx, "bad 'for' step (number expected)"))?;
    match (init, step) {
        (LuaNum::Int(i0), LuaNum::Int(st)) => prepare_int_for(cx, i0, limit, st),
        _ => prepare_float_for(cx, num_as_f64(init), num_as_f64(limit), num_as_f64(step)),
    }
}

fn prepare_int_for(
    cx: &mut NativeContext<'_>,
    init: i64,
    limit: LuaNum,
    step: i64,
) -> Result<RootId, RootedError> {
    if step == 0 {
        return Err(raise_msg(cx, "'for' step is zero"));
    }
    let Some(lim) = for_limit_int(limit, step) else {
        let skip = cx.exact_int64(FOR_MODE_SKIP);
        return cx.return_multiple(&[skip]);
    };
    let runs = if step > 0 { init <= lim } else { init >= lim };
    if !runs {
        let skip = cx.exact_int64(FOR_MODE_SKIP);
        return cx.return_multiple(&[skip]);
    }
    let span_u = if step > 0 {
        (lim as u64).wrapping_sub(init as u64) / (step as u64)
    } else {
        (init as u64).wrapping_sub(lim as u64) / step.unsigned_abs()
    };
    let rem = i64::try_from(span_u).unwrap_or(i64::MAX);
    let mode = cx.exact_int64(FOR_MODE_REM);
    let c = cx.exact_int64(init);
    let l = cx.exact_int64(lim);
    let s = cx.exact_int64(step);
    let r = cx.exact_int64(rem);
    cx.return_multiple(&[mode, c, l, s, r])
}

fn for_limit_int(limit: LuaNum, step: i64) -> Option<i64> {
    match limit {
        LuaNum::Int(i) => Some(i),
        LuaNum::Float(f) if f.is_nan() => None,
        LuaNum::Float(f) => {
            if f < I64_MIN_F64 {
                return (step < 0).then_some(i64::MIN);
            }
            if f >= I64_BOUND_F64 {
                return (step > 0).then_some(i64::MAX);
            }
            Some(if step > 0 {
                f.floor() as i64
            } else {
                f.ceil() as i64
            })
        }
    }
}

fn prepare_float_for(
    cx: &mut NativeContext<'_>,
    init: f64,
    limit: f64,
    step: f64,
) -> Result<RootId, RootedError> {
    if step == 0.0 {
        return Err(raise_msg(cx, "'for' step is zero"));
    }
    let mode_val = if (step > 0.0 && init > limit)
        || (step < 0.0 && init < limit)
        || init.is_nan()
        || limit.is_nan()
        || step.is_nan()
    {
        FOR_MODE_SKIP
    } else if step > 0.0 {
        FOR_MODE_ASC
    } else {
        FOR_MODE_DESC
    };
    let m = cx.exact_int64(mode_val);
    let c = cx.float64(init);
    let l = cx.float64(limit);
    let s = cx.float64(step);
    let u = cx.undefined();
    cx.return_multiple(&[m, c, l, s, u])
}

fn num_as_f64(n: LuaNum) -> f64 {
    match n {
        LuaNum::Int(i) => i as f64,
        LuaNum::Float(f) => f,
    }
}
