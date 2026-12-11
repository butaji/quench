//! Lua `string`, `table`, `os`, and `io` standard library host callbacks.

use super::builtins::lua_seq_len;
use super::format::{format_lua_string, lua_tostring};
use super::{LuaHost, set_multi};
use quench_runtime::{NativeContext, RootId, RootedError, ValueType};

const ARG_POS_IDX: usize = 2;
const ARG_END_IDX: usize = 3;
const APPEND_ARGC: usize = 2;
const INSERT_ARGC: usize = 3;

pub(super) fn string_format(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let fmt = args
        .first()
        .copied()
        .map(|r| cx.to_string(r))
        .transpose()?
        .unwrap_or_default();
    let rendered = format_lua_string(cx, &fmt, args.get(1..).unwrap_or(&[]))?;
    Ok(cx.string_rooted(&rendered))
}

pub(super) fn string_len(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let s = args
        .first()
        .copied()
        .map(|r| cx.to_string(r))
        .transpose()?
        .unwrap_or_default();
    Ok(cx.number(s.len() as f64))
}

pub(super) fn string_sub(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let s = args.first().copied().map(|r| cx.to_string(r)).transpose()?.unwrap_or_default();
    let bytes = s.as_bytes();
    let len = bytes.len() as isize;
    let raw_i = args
        .get(1)
        .and_then(|&r| cx.to_number(r).ok())
        .unwrap_or(1.0) as isize;
    let raw_j = args
        .get(ARG_POS_IDX)
        .and_then(|&r| cx.to_number(r).ok())
        .unwrap_or(-1.0) as isize;
    let start = normalize_pos(raw_i, len).max(1) as usize;
    let end = normalize_pos(raw_j, len).min(len);
    if end < start as isize {
        return Ok(cx.string_rooted(""));
    }
    let slice = String::from_utf8_lossy(&bytes[start - 1..end as usize]);
    Ok(cx.string_rooted(&slice))
}

pub(super) fn string_byte(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let s = args.first().copied().map(|r| cx.to_string(r)).transpose()?.unwrap_or_default();
    let bytes = s.as_bytes();
    let len = bytes.len() as isize;
    let i = normalize_pos(args.get(1).and_then(|&r| cx.to_number(r).ok()).unwrap_or(1.0) as isize, len).max(1) as usize;
    let j = normalize_pos(
        args.get(ARG_POS_IDX)
            .and_then(|&r| cx.to_number(r).ok())
            .unwrap_or(i as f64) as isize,
        len,
    )
    .min(len);
    if j < i as isize {
        return Ok(cx.undefined());
    }
    let vals: Vec<RootId> = bytes[i - 1..j as usize].iter().map(|&b| cx.number(f64::from(b))).collect();
    set_multi(cx, &vals[1..])?;
    Ok(vals[0])
}

pub(super) fn string_char(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let mut out = String::with_capacity(args.len());
    for &arg in args {
        let code = cx.to_number(arg)? as u8;
        out.push(char::from(code));
    }
    Ok(cx.string_rooted(&out))
}

pub(super) fn string_rep(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let s = args.first().copied().map(|r| cx.to_string(r)).transpose()?.unwrap_or_default();
    let n = args.get(1).and_then(|&r| cx.to_number(r).ok()).unwrap_or(0.0).max(0.0) as usize;
    Ok(cx.string_rooted(&s.repeat(n)))
}

pub(super) fn string_lower(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let s = args.first().copied().map(|r| cx.to_string(r)).transpose()?.unwrap_or_default();
    Ok(cx.string_rooted(&s.to_ascii_lowercase()))
}

pub(super) fn string_upper(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let s = args.first().copied().map(|r| cx.to_string(r)).transpose()?.unwrap_or_default();
    Ok(cx.string_rooted(&s.to_ascii_uppercase()))
}

pub(super) fn string_reverse(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let s = args.first().copied().map(|r| cx.to_string(r)).transpose()?.unwrap_or_default();
    let rev: String = s.chars().rev().collect();
    Ok(cx.string_rooted(&rev))
}

pub(super) fn table_insert(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let Some(&tbl) = args.first() else {
        return Ok(cx.undefined());
    };
    let len = lua_seq_len(cx, tbl)?;
    if args.len() == APPEND_ARGC {
        let k = cx.number((len + 1) as f64);
        cx.set_property_rooted(tbl, k, args[1], tbl)?;
    } else if args.len() >= INSERT_ARGC {
        let pos = (cx.to_number(args[1])? as usize).max(1);
        for i in (pos..=len).rev() {
            let from = cx.number(i as f64);
            let to = cx.number((i + 1) as f64);
            let v = cx.get_property_rooted(tbl, from)?;
            cx.set_property_rooted(tbl, to, v, tbl)?;
        }
        let k = cx.number(pos as f64);
        cx.set_property_rooted(tbl, k, args[ARG_POS_IDX], tbl)?;
    }
    Ok(cx.undefined())
}

pub(super) fn table_remove(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let Some(&tbl) = args.first() else {
        return Ok(cx.undefined());
    };
    let len = lua_seq_len(cx, tbl)?;
    if len == 0 {
        return Ok(cx.undefined());
    }
    let pos = args
        .get(1)
        .and_then(|&r| cx.to_number(r).ok())
        .map(|n| n as usize)
        .unwrap_or(len);
    let pos_k = cx.number(pos as f64);
    let removed = cx.get_property_rooted(tbl, pos_k)?;
    for i in pos..len {
        let next_k = cx.number((i + 1) as f64);
        let cur_k = cx.number(i as f64);
        let next = cx.get_property_rooted(tbl, next_k)?;
        cx.set_property_rooted(tbl, cur_k, next, tbl)?;
    }
    let undef = cx.undefined();
    let end_k = cx.number(len as f64);
    cx.set_property_rooted(tbl, end_k, undef, tbl)?;
    Ok(removed)
}

pub(super) fn table_concat(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let Some(&tbl) = args.first() else {
        return Ok(cx.string_rooted(""));
    };
    let sep = args.get(1).copied().map(|r| cx.to_string(r)).transpose()?.unwrap_or_default();
    let i = args
        .get(ARG_POS_IDX)
        .and_then(|&r| cx.to_number(r).ok())
        .unwrap_or(1.0) as usize;
    let j = args
        .get(ARG_END_IDX)
        .and_then(|&r| cx.to_number(r).ok())
        .map(|n| n as usize)
        .unwrap_or_else(|| lua_seq_len(cx, tbl).unwrap_or(0));
    let mut out = String::new();
    for idx in i..=j {
        if idx > i {
            out.push_str(&sep);
        }
        let k = cx.number(idx as f64);
        let v = cx.get_property_rooted(tbl, k)?;
        out.push_str(&lua_tostring(cx, v)?);
    }
    Ok(cx.string_rooted(&out))
}

const MERGE_SMALL_LEN: usize = 2;

pub(super) fn table_sort(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let Some(&tbl) = args.first() else {
        return Ok(cx.undefined());
    };
    let len = lua_seq_len(cx, tbl)?;
    let cmp = args.get(1).copied().filter(|&r| cx.value_type_rooted(r).is_some_and(|t| t != ValueType::Undefined));
    let mut items = Vec::with_capacity(len);
    for idx in 1..=len {
        let k = cx.number(idx as f64);
        items.push(cx.get_property_rooted(tbl, k)?);
    }
    if let Some(f) = cmp {
        let undef = cx.undefined();
        let mut scratch = items.clone();
        merge_sort_cmp(cx, &mut items, &mut scratch, f, undef)?;
    } else {
        sort_default(cx, &mut items)?;
    }
    for (idx, val) in items.into_iter().enumerate() {
        let k = cx.number((idx + 1) as f64);
        cx.set_property_rooted(tbl, k, val, tbl)?;
    }
    Ok(cx.undefined())
}

fn sort_default(cx: &mut NativeContext<'_>, items: &mut [RootId]) -> Result<(), RootedError> {
    let Some(&first) = items.first() else {
        return Ok(());
    };
    if cx.value_type_rooted(first) == Some(ValueType::Number) {
        let mut keyed: Vec<(f64, RootId)> = items
            .iter()
            .map(|&r| Ok((cx.to_number(r)?, r)))
            .collect::<Result<_, RootedError>>()?;
        keyed.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (dst, (_, val)) in items.iter_mut().zip(keyed) {
            *dst = val;
        }
        return Ok(());
    }
    let mut keyed: Vec<(String, RootId)> = items
        .iter()
        .map(|&r| Ok((cx.to_string(r)?, r)))
        .collect::<Result<_, RootedError>>()?;
    keyed.sort_by(|a, b| a.0.cmp(&b.0));
    for (dst, (_, val)) in items.iter_mut().zip(keyed) {
        *dst = val;
    }
    Ok(())
}

fn merge_sort_cmp(
    cx: &mut NativeContext<'_>,
    items: &mut [RootId],
    scratch: &mut [RootId],
    cmp: RootId,
    undef: RootId,
) -> Result<(), RootedError> {
    if items.len() < MERGE_SMALL_LEN {
        return Ok(());
    }
    let mid = items.len() / MERGE_SMALL_LEN;
    merge_sort_cmp(cx, &mut items[..mid], &mut scratch[..mid], cmp, undef)?;
    merge_sort_cmp(cx, &mut items[mid..], &mut scratch[mid..], cmp, undef)?;
    merge_halves(cx, items, scratch, mid, cmp, undef)
}

fn merge_halves(
    cx: &mut NativeContext<'_>,
    items: &mut [RootId],
    scratch: &mut [RootId],
    mid: usize,
    cmp: RootId,
    undef: RootId,
) -> Result<(), RootedError> {
    scratch.copy_from_slice(items);
    let (mut i, mut j, mut out) = (0usize, mid, 0usize);
    while i < mid && j < items.len() {
        let res = cx.call_rooted(cmp, undef, &[scratch[j], scratch[i]])?;
        if cx.truthy_rooted(res)? {
            items[out] = scratch[j];
            j += 1;
        } else {
            items[out] = scratch[i];
            i += 1;
        }
        out += 1;
    }
    while i < mid {
        items[out] = scratch[i];
        i += 1;
        out += 1;
    }
    while j < items.len() {
        items[out] = scratch[j];
        j += 1;
        out += 1;
    }
    Ok(())
}

pub(super) fn os_clock(cx: &mut NativeContext<'_>, _this: RootId, _args: &[RootId]) -> Result<RootId, RootedError> {
    let secs = cx.host_as::<LuaHost>().start.elapsed().as_secs_f64();
    Ok(cx.number(secs))
}

pub(super) fn os_exit(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let code = match args.first().copied() {
        Some(r) if cx.value_type_rooted(r) == Some(ValueType::Boolean) => i32::from(!cx.truthy_rooted(r)?),
        Some(r) => cx.to_number(r)? as i32,
        None => 0,
    };
    std::process::exit(code);
}

pub(super) fn io_write(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    use std::io::Write;
    let mut out = String::new();
    for &arg in args {
        out.push_str(&cx.to_string(arg)?);
    }
    let _ = std::io::stdout().write_all(out.as_bytes());
    Ok(cx.undefined())
}

pub(super) fn ipairs_next(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let (Some(&tbl), Some(&idx_root)) = (args.first(), args.get(1)) else {
        return Ok(cx.undefined());
    };
    let next_i = cx.to_number(idx_root)? + 1.0;
    let k = cx.number(next_i);
    let v = cx.get_property_rooted(tbl, k)?;
    if matches!(cx.value_type_rooted(v), Some(ValueType::Undefined)) {
        return Ok(cx.undefined());
    }
    set_multi(cx, &[v])?;
    Ok(k)
}

pub(super) fn pairs_next(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let Some(&state) = args.first() else {
        return Ok(cx.undefined());
    };
    let tbl = cx.get_named_property_rooted(state, "t")?;
    let keys = cx.get_named_property_rooted(state, "k")?;
    let len = cx.array_len_rooted(keys).unwrap_or(0);
    let i_val = cx.get_named_property_rooted(state, "i")?;
    let mut idx = cx.to_number(i_val)? as usize;
    while idx < len {
        let idx_k = cx.number(idx as f64);
        idx += 1;
        let k = cx.get_property_rooted(keys, idx_k)?;
        let v = cx.get_property_rooted(tbl, k)?;
        if !matches!(cx.value_type_rooted(v), Some(ValueType::Undefined)) {
            let next_i = cx.number(idx as f64);
            cx.set_named_property_rooted(state, "i", next_i)?;
            set_multi(cx, &[v])?;
            return Ok(k);
        }
    }
    Ok(cx.undefined())
}

fn normalize_pos(pos: isize, len: isize) -> isize {
    if pos < 0 { len + pos + 1 } else { pos }
}
