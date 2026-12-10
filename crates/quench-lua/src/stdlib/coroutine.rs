//! Lua 5.4 `coroutine.*` standard library functions.

use super::helpers::check_arg;
use quench_runtime::{CoroutineResume, CoroutineStatus, NativeContext, RootId, RootedError};

pub(crate) fn host_co_create(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let f = check_arg(args, cx, "create", 1)?;
    cx.create_coroutine(f)
}

pub(crate) fn host_co_resume(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let co = check_arg(args, cx, "resume", 1)?;
    let resume_args = if args.len() > 1 { &args[1..] } else { &[] };
    match cx.resume_coroutine(co, resume_args) {
        Ok(CoroutineResume::Yielded(vals) | CoroutineResume::Returned(vals)) => {
            let mut out = Vec::with_capacity(1 + vals.len());
            out.push(cx.boolean(true));
            out.extend_from_slice(&vals);
            cx.return_multiple(&out)
        }
        Err(err) => {
            let f = cx.boolean(false);
            let msg = err
                .exception
                .unwrap_or_else(|| cx.string_rooted(&err.to_string()));
            cx.return_multiple(&[f, msg])
        }
    }
}

pub(crate) fn host_co_yield(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    cx.yield_coroutine(args)
}

pub(crate) fn host_co_status(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let co = check_arg(args, cx, "status", 1)?;
    let text = match cx.coroutine_status(co)? {
        CoroutineStatus::Suspended => "suspended",
        CoroutineStatus::Running => "running",
        CoroutineStatus::Normal => "normal",
        CoroutineStatus::Dead => "dead",
    };
    Ok(cx.string_rooted(text))
}

pub(crate) fn host_co_running(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    _args: &[RootId],
) -> Result<RootId, RootedError> {
    let (co, is_main) = cx.running_coroutine();
    let flag = cx.boolean(is_main);
    cx.return_multiple(&[co, flag])
}

pub(crate) fn host_co_isyieldable(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    _args: &[RootId],
) -> Result<RootId, RootedError> {
    Ok(cx.boolean(cx.is_yieldable()))
}

pub(crate) fn host_co_wrap(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let f = check_arg(args, cx, "wrap", 1)?;
    let co = cx.create_coroutine(f)?;
    cx.host_function_with_data(super::CO_WRAP_CALL_ID, co)
}

pub(crate) fn host_co_wrap_call(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let co = cx.host_function_data()?;
    match cx.resume_coroutine(co, args)? {
        CoroutineResume::Yielded(vals) | CoroutineResume::Returned(vals) => {
            cx.return_multiple(&vals)
        }
    }
}
