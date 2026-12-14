//! Lua 5.4 numeric `for` preparation helper.

use super::helpers::{I64_BOUND_F64, I64_MIN_F64, LuaNum, opt_lua_num, raise_msg};
use crate::numeric_for::{MODE_ASC, MODE_DESC, MODE_REM, MODE_SKIP};
use quench_runtime::{NativeContext, RootId, RootedError};

const FOR_PREP_STEP_ARG_IDX: usize = 2;

/// String conversion of the initial value or step selects a floating loop,
/// even if the text would parse as an integer. A limit never selects the mode.
fn counter_operand(cx: &mut NativeContext<'_>, arg: RootId) -> Result<Option<LuaNum>, RootedError> {
    let value = opt_lua_num(cx, arg)?;
    if let Some(LuaNum::Int(i)) = value
        && cx.value_type_rooted(arg) == Some(quench_runtime::ValueType::String)
    {
        return Ok(Some(LuaNum::Float(i as f64)));
    }
    Ok(value)
}

pub(crate) fn host_for_prep(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let init = counter_operand(cx, args[0])?
        .ok_or_else(|| raise_msg(cx, "bad 'for' initial value (number expected)"))?;
    let limit = opt_lua_num(cx, args[1])?
        .ok_or_else(|| raise_msg(cx, "bad 'for' limit (number expected)"))?;
    let step = counter_operand(cx, args[FOR_PREP_STEP_ARG_IDX])?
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
        let skip = cx.exact_int64(MODE_SKIP);
        return cx.return_multiple(&[skip]);
    };
    let runs = if step > 0 { init <= lim } else { init >= lim };
    if !runs {
        let skip = cx.exact_int64(MODE_SKIP);
        return cx.return_multiple(&[skip]);
    }
    let span_u = if step > 0 {
        (lim as u64).wrapping_sub(init as u64) / (step as u64)
    } else {
        (init as u64).wrapping_sub(lim as u64) / step.unsigned_abs()
    };
    let rem = i64::try_from(span_u).unwrap_or(i64::MAX);
    let mode = cx.exact_int64(MODE_REM);
    let c = cx.exact_int64(init);
    let l = cx.exact_int64(lim);
    let s = cx.exact_int64(step);
    let r = cx.exact_int64(rem);
    cx.return_multiple(&[mode, c, l, s, r])
}

fn for_limit_int(limit: LuaNum, step: i64) -> Option<i64> {
    match limit {
        LuaNum::Int(i) => Some(i),
        LuaNum::Float(f) => {
            if f.is_nan() || f < I64_MIN_F64 {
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
    // Lua skips on a strict comparison, then continues on an inclusive
    // comparison. An unordered pair can therefore run exactly once.
    let ascending = step > 0.0;
    let skip = if ascending {
        init > limit
    } else {
        init < limit
    };
    if skip {
        let skip = cx.exact_int64(MODE_SKIP);
        return cx.return_multiple(&[skip]);
    }
    let (mode, u) = if init.is_nan() || limit.is_nan() || step.is_nan() {
        (MODE_REM, cx.exact_int64(0))
    } else {
        (if ascending { MODE_ASC } else { MODE_DESC }, cx.undefined())
    };
    let m = cx.exact_int64(mode);
    let c = cx.float64(init);
    let l = cx.float64(limit);
    let s = cx.float64(step);
    cx.return_multiple(&[m, c, l, s, u])
}

fn num_as_f64(n: LuaNum) -> f64 {
    match n {
        LuaNum::Int(i) => i as f64,
        LuaNum::Float(f) => f,
    }
}
