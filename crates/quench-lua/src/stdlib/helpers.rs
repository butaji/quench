//! Shared Lua value conversions, string byte codecs, error raising, and compiler runtime helpers.

use quench_runtime::{NativeContext, RootId, RootedError, ValueType};

pub(crate) use quench_runtime::string_patterns::helpers::{
    LuaNum, alloc_lua_bytes, bad_arg, check_arg, extract_lua_bytes, float_as_exact_i64, format_lua_float,
    lookup_meta_field, lua_type_name, raise_msg, to_lua_integer, with_lua_bytes,
};
pub(super) use quench_runtime::string_patterns::helpers::{ARG_2, ARG_3, I64_BOUND_F64, I64_MIN_F64};

pub(crate) fn opt_lua_num(cx: &mut NativeContext<'_>, val: RootId) -> Result<Option<LuaNum>, RootedError> {
    quench_runtime::string_patterns::helpers::opt_lua_num(cx, val, &super::base::NUMBER_PARSER)
}

/// `read` of argument `idx` of `fn_name` as Lua bytes: a string's (`with_lua_bytes`) or a
/// Number's text; a "string expected" error for any other value.
pub(crate) fn with_bytes_arg<R>(
    cx: &mut NativeContext<'_>,
    arg: RootId,
    fn_name: &str,
    idx: usize,
    read: impl FnOnce(&[u8]) -> R,
) -> Result<R, RootedError> {
    let mut read = Some(read);
    if let Some(result) = with_lua_bytes(cx, arg, |bytes| (read.take().expect("read once"))(bytes))? {
        return Ok(result);
    }
    let read = read.expect("string read none");
    if let Some(n) = cx.from_exact_int64(arg) {
        return Ok(read(n.to_string().as_bytes()));
    }
    if cx.value_type_rooted(arg) == Some(ValueType::Number) {
        let f = cx.to_number(arg)?;
        return Ok(read(format_lua_float(f).as_bytes()));
    }
    Err(bad_arg(cx, fn_name, idx, "string expected"))
}

pub(crate) fn coerce_bytes_arg(
    cx: &mut NativeContext<'_>,
    arg: RootId,
    fn_name: &str,
    idx: usize,
) -> Result<Vec<u8>, RootedError> {
    with_bytes_arg(cx, arg, fn_name, idx, <[u8]>::to_vec)
}

pub(crate) fn opt_float_arg(
    cx: &mut NativeContext<'_>,
    val: RootId,
) -> Result<Option<f64>, RootedError> {
    if let Some(n) = cx.from_exact_int64(val) {
        return Ok(Some(n as f64));
    }
    if cx.value_type_rooted(val) == Some(ValueType::Number) {
        return Ok(Some(cx.to_number(val)?));
    }
    if let Some(bytes) = extract_lua_bytes(cx, val)? {
        let s = String::from_utf8_lossy(&bytes);
        return Ok(super::base::NUMBER_PARSER.parse(&s).map(|n| match n {
            LuaNum::Int(i) => i as f64,
            LuaNum::Float(f) => f,
        }));
    }
    Ok(None)
}

pub(super) const ARG_4: usize = 4;

pub(crate) fn host_ret(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    cx.return_multiple(args)
}

pub(crate) fn host_ret_tail(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let last_count = cx.last_return_count();
    let extra = cx.take_extra_returns();
    let Some((window, extra)) = quench_runtime::staged::host_rows::trailing_returns(args, last_count, &extra) else {
        return cx.return_multiple(&[]);
    };
    let mut out = Vec::with_capacity(window.len() + extra.len());
    out.extend_from_slice(window);
    out.extend_from_slice(extra);
    cx.return_multiple(&out)
}

pub(crate) fn host_ret_spread(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let Some((&rest_arr, prefix)) = args.split_last() else {
        return cx.return_multiple(&[]);
    };
    let rest_len = cx.raw_len(rest_arr).max(0) as usize;
    let mut out = Vec::with_capacity(prefix.len() + rest_len);
    out.extend_from_slice(prefix);
    for i in 0..rest_len {
        let k = cx.exact_int64(i as i64);
        out.push(cx.raw_get(rest_arr, k));
    }
    cx.return_multiple(&out)
}

pub(crate) fn host_take_extra(cx: &mut NativeContext<'_>, _this: RootId, _args: &[RootId]) -> Result<RootId, RootedError> {
    let extra = cx.take_extra_returns();
    let arr = cx.create_indexed_table(extra.len(), false);
    for (i, &val) in extra.iter().enumerate() {
        let k = cx.exact_int64(i as i64);
        cx.raw_set(arr, k, val)?;
    }
    Ok(arr)
}

pub(crate) fn host_take_extra1(cx: &mut NativeContext<'_>, _this: RootId, _args: &[RootId]) -> Result<RootId, RootedError> {
    Ok(cx.take_first_extra_return())
}

pub(crate) fn host_pack_tail(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let last_count = cx.last_return_count();
    let extra = cx.take_extra_returns();
    let Some((window, extra)) = quench_runtime::staged::host_rows::trailing_returns(args, last_count, &extra) else {
        return Ok(cx.create_indexed_table(0, false));
    };
    let arr = cx.create_indexed_table(window.len() + extra.len(), false);
    for (i, &v) in window.iter().chain(extra).enumerate() {
        let k = cx.exact_int64(i as i64);
        cx.raw_set(arr, k, v)?;
    }
    Ok(arr)
}

pub(crate) fn host_pack_spread(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let Some((&rest_arr, prefix)) = args.split_last() else {
        return Ok(cx.create_indexed_table(0, false));
    };
    let rest_len = cx.raw_len(rest_arr).max(0) as usize;
    let arr = cx.create_indexed_table(prefix.len() + rest_len, false);
    for (i, &v) in prefix.iter().enumerate() {
        let k = cx.exact_int64(i as i64);
        cx.raw_set(arr, k, v)?;
    }
    for i in 0..rest_len {
        let src_k = cx.exact_int64(i as i64);
        let dst_k = cx.exact_int64((prefix.len() + i) as i64);
        let v = cx.raw_get(rest_arr, src_k);
        cx.raw_set(arr, dst_k, v)?;
    }
    Ok(arr)
}

const APPEND_HELPER_MIN_ARGS: usize = 3;
const APPEND_HELPER_VAL_IDX: usize = 2;

pub(crate) fn host_append_tail(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let last_count = cx.last_return_count();
    let extra = cx.take_extra_returns();
    if args.len() < APPEND_HELPER_MIN_ARGS || last_count == 0 {
        return Ok(cx.undefined());
    }
    let (tbl, start, first) = (
        args[0],
        cx.from_exact_int64(args[1]).unwrap_or(1),
        args[APPEND_HELPER_VAL_IDX],
    );
    let k0 = cx.exact_int64(start);
    cx.raw_set(tbl, k0, first)?;
    for (i, &v) in extra.iter().enumerate() {
        let ki = cx.exact_int64(start + 1 + i as i64);
        cx.raw_set(tbl, ki, v)?;
    }
    Ok(cx.undefined())
}

pub(crate) fn host_append_spread(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    if args.len() < APPEND_HELPER_MIN_ARGS {
        return Ok(cx.undefined());
    }
    let (tbl, start, rest_arr) = (
        args[0],
        cx.from_exact_int64(args[1]).unwrap_or(1),
        args[APPEND_HELPER_VAL_IDX],
    );
    let len = cx.raw_len(rest_arr).max(0) as usize;
    for i in 0..len {
        let src_k = cx.exact_int64(i as i64);
        let dst_k = cx.exact_int64(start + i as i64);
        let v = cx.raw_get(rest_arr, src_k);
        cx.raw_set(tbl, dst_k, v)?;
    }
    Ok(cx.undefined())
}

pub(crate) fn host_close_var(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let val = args.first().copied().unwrap_or_else(|| cx.undefined());
    if matches!(cx.value_type_rooted(val), None | Some(ValueType::Undefined | ValueType::Null | ValueType::Boolean)) {
        return Ok(cx.undefined());
    }
    let err = args.get(1).copied().unwrap_or_else(|| cx.undefined());
    let Some(hook) = lookup_meta_field(cx, val, "__close") else {
        return Err(raise_msg(cx, "variable got a non-closable value"));
    };
    let undef = cx.undefined();
    cx.call_rooted(hook, undef, &[val, err])?;
    Ok(cx.undefined())
}
