//! Shared Lua value conversions, string byte codecs, error raising, and compiler runtime helpers.

use quench_runtime::vm::wtf16::Units;
use quench_runtime::{NativeContext, RootId, RootedError, ValueType};

pub(crate) fn alloc_lua_bytes(cx: &mut NativeContext<'_>, bytes: &[u8]) -> RootId {
    if bytes.iter().all(u8::is_ascii) {
        let text = std::str::from_utf8(bytes).expect("verified ascii");
        return cx.string_rooted(text);
    }
    let units: Vec<u16> = bytes.iter().map(|&b| u16::from(b)).collect();
    cx.string_units_rooted(&units)
}

/// `read` of the Lua bytes of the string at `root`, in place for a one-byte string; a wide
/// one's are its units where each fits a byte, else its UTF-8. `None` for a non-string.
pub(crate) fn with_lua_bytes<R>(
    cx: &mut NativeContext<'_>,
    root: RootId,
    read: impl FnOnce(&[u8]) -> R,
) -> Result<Option<R>, RootedError> {
    cx.string_units_with(root, |units| match units {
        Units::Ascii(bytes) | Units::Latin1(bytes) => read(bytes),
        Units::Wide(wide) if wide.iter().all(|&u| u <= u16::from(u8::MAX)) => {
            read(&wide.iter().map(|&u| u as u8).collect::<Vec<u8>>())
        }
        Units::Wide(wide) => read(String::from_utf16_lossy(wide).as_bytes()),
    })
}

pub(crate) fn extract_lua_bytes(
    cx: &mut NativeContext<'_>,
    root: RootId,
) -> Result<Option<Vec<u8>>, RootedError> {
    with_lua_bytes(cx, root, <[u8]>::to_vec)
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
    if let Some(result) = with_lua_bytes(cx, arg, |bytes| (read.take().expect("read once"))(bytes))?
    {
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

pub(crate) fn format_lua_float(v: f64) -> String {
    if v.is_nan() {
        return "nan".to_owned();
    }
    if v.is_infinite() {
        return if v.is_sign_negative() { "-inf" } else { "inf" }.to_owned();
    }
    if v == 0.0 && v.is_sign_negative() {
        "-0.0".to_owned()
    } else {
        let mut s = format!("{v}");
        if !s.contains('.') && !s.contains('e') && !s.contains('E') {
            s.push_str(".0");
        }
        s
    }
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
        return Ok(
            super::helpers_num::parse_lua_number_str(s.trim()).map(|n| match n {
                LuaNum::Int(i) => i as f64,
                LuaNum::Float(f) => f,
            }),
        );
    }
    Ok(None)
}

#[derive(Clone, Copy)]
pub(crate) enum LuaNum {
    Int(i64),
    Float(f64),
}

pub(crate) fn opt_lua_num(
    cx: &mut NativeContext<'_>,
    val: RootId,
) -> Result<Option<LuaNum>, RootedError> {
    if let Some(i) = cx.from_exact_int64(val) {
        return Ok(Some(LuaNum::Int(i)));
    }
    if cx.value_type_rooted(val) == Some(ValueType::Number) {
        return Ok(Some(LuaNum::Float(cx.to_number(val)?)));
    }
    if let Some(bytes) = extract_lua_bytes(cx, val)? {
        return Ok(super::helpers_num::parse_lua_number_str(
            String::from_utf8_lossy(&bytes).trim(),
        ));
    }
    Ok(None)
}

pub(crate) fn to_lua_integer(cx: &mut NativeContext<'_>, val: RootId) -> Option<i64> {
    if let Some(i) = cx.from_exact_int64(val) {
        return Some(i);
    }
    if cx.value_type_rooted(val) == Some(ValueType::Number)
        && let Ok(f) = cx.to_number(val)
    {
        return float_as_exact_i64(f);
    }
    None
}

pub(super) const ARG_2: usize = 2;
pub(super) const ARG_3: usize = 3;
pub(super) const ARG_4: usize = 4;
pub(super) const I64_MIN_F64: f64 = -9223372036854775808.0;
pub(super) const I64_BOUND_F64: f64 = 9223372036854775808.0;

pub(crate) fn float_as_exact_i64(f: f64) -> Option<i64> {
    if f.is_finite() && f.fract() == 0.0 && (I64_MIN_F64..I64_BOUND_F64).contains(&f) {
        Some(f as i64)
    } else {
        None
    }
}

pub(crate) fn lua_type_name(cx: &NativeContext<'_>, val: RootId) -> &'static str {
    if cx.is_coroutine_rooted(val) {
        return "thread";
    }
    match cx.value_type_rooted(val) {
        Some(ValueType::Undefined | ValueType::Null) | None => "nil",
        Some(ValueType::Boolean) => "boolean",
        Some(ValueType::Number) => "number",
        Some(ValueType::String) => "string",
        Some(ValueType::Function) => "function",
        Some(_) => "table",
    }
}

pub(crate) fn raise_msg(cx: &mut NativeContext<'_>, msg: &str) -> RootedError {
    let err = cx.string_rooted(msg);
    cx.throw(err)
}

pub(crate) fn bad_arg(
    cx: &mut NativeContext<'_>,
    fn_name: &str,
    idx: usize,
    msg: &str,
) -> RootedError {
    raise_msg(cx, &format!("bad argument #{idx} to '{fn_name}' ({msg})"))
}

pub(crate) fn check_arg(
    args: &[RootId],
    cx: &mut NativeContext<'_>,
    fn_name: &str,
    idx: usize,
) -> Result<RootId, RootedError> {
    args.get(idx - 1)
        .copied()
        .ok_or_else(|| bad_arg(cx, fn_name, idx, "value expected"))
}

pub(crate) fn lookup_meta_field(
    cx: &mut NativeContext<'_>,
    val: RootId,
    field: &str,
) -> Option<RootId> {
    let mt = cx.get_meta_descriptor(val);
    if matches!(
        cx.value_type_rooted(mt),
        None | Some(ValueType::Undefined | ValueType::Null)
    ) {
        return None;
    }
    let key = cx.string_rooted(field);
    let hook = cx.raw_get(mt, key);
    if matches!(
        cx.value_type_rooted(hook),
        None | Some(ValueType::Undefined | ValueType::Null)
    ) {
        None
    } else {
        Some(hook)
    }
}

pub(crate) fn host_ret(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    cx.return_multiple(args)
}

pub(crate) fn host_ret_tail(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let last_count = cx.last_return_count();
    let extra = cx.take_extra_returns();
    if args.is_empty() {
        return cx.return_multiple(&[]);
    }
    let prefix = &args[..args.len() - 1];
    let mut out = Vec::with_capacity(prefix.len() + usize::from(last_count > 0) + extra.len());
    out.extend_from_slice(prefix);
    if last_count > 0 {
        out.push(args[args.len() - 1]);
        out.extend_from_slice(&extra);
    }
    cx.return_multiple(&out)
}

pub(crate) fn host_ret_spread(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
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

pub(crate) fn host_take_extra(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    _args: &[RootId],
) -> Result<RootId, RootedError> {
    let extra = cx.take_extra_returns();
    let arr = cx.create_indexed_table(extra.len(), false);
    for (i, &val) in extra.iter().enumerate() {
        let k = cx.exact_int64(i as i64);
        cx.raw_set(arr, k, val)?;
    }
    Ok(arr)
}

pub(crate) fn host_take_extra1(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    _args: &[RootId],
) -> Result<RootId, RootedError> {
    Ok(cx.take_first_extra_return())
}

pub(crate) fn host_pack_tail(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let last_count = cx.last_return_count();
    let extra = cx.take_extra_returns();
    let Some((&tail_first, prefix)) = args.split_last() else {
        return Ok(cx.create_indexed_table(0, false));
    };
    let tail_total = if last_count == 0 { 0 } else { 1 + extra.len() };
    let arr = cx.create_indexed_table(prefix.len() + tail_total, false);
    for (i, &v) in prefix.iter().enumerate() {
        let k = cx.exact_int64(i as i64);
        cx.raw_set(arr, k, v)?;
    }
    if tail_total > 0 {
        let k = cx.exact_int64(prefix.len() as i64);
        cx.raw_set(arr, k, tail_first)?;
        for (i, &v) in extra.iter().enumerate() {
            let ki = cx.exact_int64((prefix.len() + 1 + i) as i64);
            cx.raw_set(arr, ki, v)?;
        }
    }
    Ok(arr)
}

pub(crate) fn host_pack_spread(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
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

pub(crate) fn host_append_tail(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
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

pub(crate) fn host_append_spread(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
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

pub(crate) fn host_close_var(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let val = args.first().copied().unwrap_or_else(|| cx.undefined());
    if matches!(
        cx.value_type_rooted(val),
        None | Some(ValueType::Undefined | ValueType::Null | ValueType::Boolean)
    ) {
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
