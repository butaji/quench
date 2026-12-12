//! Lua 5.4 `string.*` standard library and primitive string metatable setup.

use super::helpers::{
    ARG_2, ARG_3, alloc_lua_bytes, bad_arg, check_arg, coerce_bytes_arg, to_lua_integer,
    with_bytes_arg,
};
use quench_runtime::{NativeContext, RootId, RootedError, ValueType};

pub(crate) fn install_string(
    cx: &mut NativeContext<'_>,
    globals: RootId,
) -> Result<(), RootedError> {
    let tbl = cx.create_bare_object();
    for &(pub_name, host_name) in &[
        ("byte", "\0host:qlua_str_byte"),
        ("char", "\0host:qlua_str_char"),
        ("len", "\0host:qlua_str_len"),
        ("sub", "\0host:qlua_str_sub"),
        ("rep", "\0host:qlua_str_rep"),
        ("reverse", "\0host:qlua_str_reverse"),
        ("lower", "\0host:qlua_str_lower"),
        ("upper", "\0host:qlua_str_upper"),
        ("format", "\0host:qlua_str_format"),
        ("find", "\0host:qlua_str_find"),
        ("match", "\0host:qlua_str_match"),
        ("gmatch", "\0host:qlua_str_gmatch"),
        ("gsub", "\0host:qlua_str_gsub"),
    ] {
        let kh = cx.string_rooted(host_name);
        let fv = cx.raw_get(globals, kh);
        let kp = cx.string_rooted(pub_name);
        cx.raw_set(tbl, kp, fv)?;
    }
    let sk = cx.string_rooted("string");
    cx.raw_set(globals, sk, tbl)?;

    let str_mt = cx.create_bare_object();
    let idx_k = cx.string_rooted("__index");
    cx.raw_set(str_mt, idx_k, tbl)?;
    super::string_arith::install_string_arith_mt(cx, globals, str_mt)?;
    cx.set_string_prototype(str_mt);
    Ok(())
}

pub(crate) fn host_str_len(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let arg = check_arg(args, cx, "len", 1)?;
    let len = with_bytes_arg(cx, arg, "len", 1, <[u8]>::len)?;
    Ok(cx.exact_int64(len as i64))
}

const ARG_IDX_END_OR_SEP: usize = 2;
const MAX_BYTE_VALUE: i64 = 255;

pub(crate) fn host_str_byte(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let arg = check_arg(args, cx, "byte", 1)?;
    let i_raw = args
        .get(1)
        .copied()
        .and_then(|v| to_lua_integer(cx, v))
        .unwrap_or(1);
    let j_raw = args
        .get(ARG_IDX_END_OR_SEP)
        .copied()
        .and_then(|v| to_lua_integer(cx, v))
        .unwrap_or(i_raw);
    let picked = with_bytes_arg(cx, arg, "byte", 1, |s| {
        let len = s.len() as i64;
        let i = resolve_pos(i_raw, len).max(1) as usize;
        let j = resolve_pos(j_raw, len).min(len) as usize;
        s.get(i - 1..j).map(<[u8]>::to_vec).unwrap_or_default()
    })?;
    let vals: Vec<RootId> = picked
        .into_iter()
        .map(|b| cx.exact_int64(i64::from(b)))
        .collect();
    cx.return_multiple(&vals)
}

pub(crate) fn host_str_char(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let mut out = Vec::with_capacity(args.len());
    for (idx, &a) in args.iter().enumerate() {
        let v = to_lua_integer(cx, a)
            .ok_or_else(|| bad_arg(cx, "char", idx + 1, "integer expected"))?;
        if !(0..=MAX_BYTE_VALUE).contains(&v) {
            return Err(bad_arg(cx, "char", idx + 1, "value out of range"));
        }
        out.push(v as u8);
    }
    Ok(alloc_lua_bytes(cx, &out))
}

pub(crate) fn host_str_sub(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let a1 = check_arg(args, cx, "sub", 1)?;
    let len = with_bytes_arg(cx, a1, "sub", 1, <[u8]>::len)? as i64;
    let a2 = check_arg(args, cx, "sub", ARG_2)?;
    let i_raw =
        to_lua_integer(cx, a2).ok_or_else(|| bad_arg(cx, "sub", ARG_2, "integer expected"))?;
    let j_raw = args
        .get(ARG_IDX_END_OR_SEP)
        .copied()
        .filter(|&v| {
            !matches!(
                cx.value_type_rooted(v),
                None | Some(ValueType::Undefined | ValueType::Null)
            )
        })
        .map(|v| to_lua_integer(cx, v).ok_or_else(|| bad_arg(cx, "sub", ARG_3, "integer expected")))
        .transpose()?
        .unwrap_or(-1);
    let i = resolve_pos(i_raw, len).max(1) as usize;
    let j = resolve_pos(j_raw, len).min(len).max(0) as usize;
    let part = with_bytes_arg(cx, a1, "sub", 1, |s| {
        s.get(i - 1..j).map(<[u8]>::to_vec).unwrap_or_default()
    })?;
    Ok(alloc_lua_bytes(cx, &part))
}

pub(crate) fn host_str_rep(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let a1 = check_arg(args, cx, "rep", 1)?;
    let s = coerce_bytes_arg(cx, a1, "rep", 1)?;
    let a2 = check_arg(args, cx, "rep", ARG_2)?;
    let n = to_lua_integer(cx, a2).ok_or_else(|| bad_arg(cx, "rep", ARG_2, "integer expected"))?;
    if n <= 0 {
        return Ok(alloc_lua_bytes(cx, b""));
    }
    let sep = match args.get(ARG_IDX_END_OR_SEP).copied().filter(|&v| {
        !matches!(
            cx.value_type_rooted(v),
            None | Some(ValueType::Undefined | ValueType::Null)
        )
    }) {
        Some(v) => coerce_bytes_arg(cx, v, "rep", ARG_3)?,
        None => Vec::new(),
    };
    let n_us = n as usize;
    let mut out = Vec::with_capacity(
        s.len().saturating_mul(n_us) + sep.len().saturating_mul(n_us.saturating_sub(1)),
    );
    for k in 0..n_us {
        if k > 0 {
            out.extend_from_slice(&sep);
        }
        out.extend_from_slice(&s);
    }
    Ok(alloc_lua_bytes(cx, &out))
}

pub(crate) fn host_str_reverse(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let a1 = check_arg(args, cx, "reverse", 1)?;
    let mut s = coerce_bytes_arg(cx, a1, "reverse", 1)?;
    s.reverse();
    Ok(alloc_lua_bytes(cx, &s))
}

pub(crate) fn host_str_lower(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let a1 = check_arg(args, cx, "lower", 1)?;
    let mut s = coerce_bytes_arg(cx, a1, "lower", 1)?;
    s.make_ascii_lowercase();
    Ok(alloc_lua_bytes(cx, &s))
}

pub(crate) fn host_str_upper(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let a1 = check_arg(args, cx, "upper", 1)?;
    let mut s = coerce_bytes_arg(cx, a1, "upper", 1)?;
    s.make_ascii_uppercase();
    Ok(alloc_lua_bytes(cx, &s))
}

fn resolve_pos(pos: i64, len: i64) -> i64 {
    if pos >= 0 { pos } else { len + pos + 1 }
}
