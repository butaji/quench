//! Lua 5.4 table and coroutine libraries (`table.*`, `coroutine.*`).

use super::helpers::{
    ARG_2, ARG_3, ARG_4, alloc_lua_bytes, bad_arg, check_arg, lookup_meta_field, to_lua_integer,
};
use quench_runtime::{NativeContext, RootId, RootedError, ValueType};

pub(crate) fn install_table_and_coroutine(cx: &mut NativeContext<'_>, globals: RootId) -> Result<(), RootedError> {
    let tbl = cx.create_indexed_table(0, true);
    for &(pub_name, host_name) in &[
        ("insert", "\0host:qlua_tbl_insert"),
        ("remove", "\0host:qlua_tbl_remove"),
        ("concat", "\0host:qlua_tbl_concat"),
        ("sort", "\0host:qlua_tbl_sort"),
        ("pack", "\0host:qlua_tbl_pack"),
        ("unpack", "\0host:qlua_tbl_unpack"),
        ("move", "\0host:qlua_tbl_move"),
    ] {
        bind_global_to_table(cx, globals, tbl, pub_name, host_name)?;
    }
    let tbl_k = cx.string_rooted("table");
    cx.raw_set(globals, tbl_k, tbl)?;

    let co = cx.create_indexed_table(0, true);
    for &(pub_name, host_name) in &[
        ("create", "\0host:qlua_co_create"),
        ("resume", "\0host:qlua_co_resume"),
        ("yield", "\0host:qlua_co_yield"),
        ("status", "\0host:qlua_co_status"),
        ("running", "\0host:qlua_co_running"),
        ("isyieldable", "\0host:qlua_co_isyieldable"),
        ("wrap", "\0host:qlua_co_wrap"),
    ] {
        bind_global_to_table(cx, globals, co, pub_name, host_name)?;
    }
    let co_k = cx.string_rooted("coroutine");
    cx.raw_set(globals, co_k, co)
}

fn bind_global_to_table(
    cx: &mut NativeContext<'_>,
    globals: RootId,
    tbl: RootId,
    pub_name: &str,
    host_name: &str,
) -> Result<(), RootedError> {
    let kh = cx.string_rooted(host_name);
    let f = cx.raw_get(globals, kh);
    let kp = cx.string_rooted(pub_name);
    cx.raw_set(tbl, kp, f)
}

fn lua_len(cx: &mut NativeContext<'_>, t: RootId) -> Result<i64, RootedError> {
    if let Some(hook) = lookup_meta_field(cx, t, "__len") {
        let undef = cx.undefined();
        let res = cx.call_rooted(hook, undef, &[t])?;
        return to_lua_integer(cx, res).ok_or_else(|| bad_arg(cx, "length", 1, "integer expected"));
    }
    Ok(cx.raw_len(t))
}

fn tbl_get(cx: &mut NativeContext<'_>, t: RootId, i: i64) -> Result<RootId, RootedError> {
    let key = cx.exact_int64(i);
    let raw = cx.raw_get(t, key);
    if !matches!(cx.value_type_rooted(raw), None | Some(ValueType::Undefined | ValueType::Null)) {
        return Ok(raw);
    }
    if let Some(hook) = lookup_meta_field(cx, t, "__index") {
        if cx.is_callable_rooted(hook)? {
            let undef = cx.undefined();
            return cx.call_rooted(hook, undef, &[t, key]);
        }
        return tbl_get(cx, hook, i);
    }
    Ok(cx.undefined())
}

fn tbl_set(cx: &mut NativeContext<'_>, t: RootId, i: i64, v: RootId) -> Result<(), RootedError> {
    let key = cx.exact_int64(i);
    if let Some(hook) = lookup_meta_field(cx, t, "__newindex") {
        let raw = cx.raw_get(t, key);
        if matches!(cx.value_type_rooted(raw), None | Some(ValueType::Undefined | ValueType::Null)) {
            if cx.is_callable_rooted(hook)? {
                let undef = cx.undefined();
                cx.call_rooted(hook, undef, &[t, key, v])?;
                return Ok(());
            }
            return tbl_set(cx, hook, i, v);
        }
    }
    cx.raw_set(t, key, v)
}

const INSERT_APPEND_ARGS: usize = 2;
const INSERT_POS_ARGS: usize = 3;
const INSERT_VAL_IDX: usize = 2;
const CONCAT_START_IDX: usize = 2;
const CONCAT_END_IDX: usize = 3;
const UNPACK_END_IDX: usize = 2;
const MOVE_DST_TBL_IDX: usize = 4;
const MIDPOINT_DIVISOR: usize = 2;

pub(crate) fn host_tbl_insert(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let tbl = check_arg(args, cx, "insert", 1)?;
    let len = lua_len(cx, tbl)?;
    let e = len + 1;
    let (pos, val) = if args.len() == INSERT_APPEND_ARGS {
        (e, args[1])
    } else if args.len() >= INSERT_POS_ARGS {
        let p = to_lua_integer(cx, args[1]).ok_or_else(|| bad_arg(cx, "insert", ARG_2, "integer expected"))?;
        if p < 1 || p > e {
            return Err(bad_arg(cx, "insert", ARG_2, "position out of bounds"));
        }
        (p, args[INSERT_VAL_IDX])
    } else {
        return Err(bad_arg(cx, "insert", ARG_2, "wrong number of arguments"));
    };
    for i in (pos + 1..=e).rev() {
        let v = tbl_get(cx, tbl, i - 1)?;
        tbl_set(cx, tbl, i, v)?;
    }
    tbl_set(cx, tbl, pos, val)?;
    Ok(cx.undefined())
}

pub(crate) fn host_tbl_remove(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let tbl = check_arg(args, cx, "remove", 1)?;
    let len = lua_len(cx, tbl)?;
    let pos = match args.get(1).copied().filter(|&v| !matches!(cx.value_type_rooted(v), None | Some(ValueType::Undefined | ValueType::Null))) {
        Some(v) => to_lua_integer(cx, v).ok_or_else(|| bad_arg(cx, "remove", ARG_2, "integer expected"))?,
        None => len,
    };
    if pos != len && (pos < 1 || pos > len + 1) {
        return Err(bad_arg(cx, "remove", ARG_2, "position out of bounds"));
    }
    let result = tbl_get(cx, tbl, pos)?;
    for i in pos..len {
        let v = tbl_get(cx, tbl, i + 1)?;
        tbl_set(cx, tbl, i, v)?;
    }
    let u = cx.undefined();
    tbl_set(cx, tbl, len, u)?;
    Ok(result)
}

pub(crate) fn host_tbl_concat(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let tbl = check_arg(args, cx, "concat", 1)?;
    let len = lua_len(cx, tbl)?;
    let sep = match args.get(1).copied().filter(|&v| !matches!(cx.value_type_rooted(v), None | Some(ValueType::Undefined | ValueType::Null))) {
        Some(v) => super::helpers::coerce_bytes_arg(cx, v, "concat", ARG_2)?,
        None => Vec::new(),
    };
    let i_start = args.get(CONCAT_START_IDX).copied().and_then(|v| to_lua_integer(cx, v)).unwrap_or(1);
    let i_end = args.get(CONCAT_END_IDX).copied().and_then(|v| to_lua_integer(cx, v)).unwrap_or(len);
    let mut out = Vec::new();
    for i in i_start..=i_end {
        if i > i_start {
            out.extend_from_slice(&sep);
        }
        let item = tbl_get(cx, tbl, i)?;
        let bytes = super::helpers::coerce_bytes_arg(cx, item, "concat", 1)?;
        out.extend_from_slice(&bytes);
    }
    Ok(alloc_lua_bytes(cx, &out))
}

pub(crate) fn host_tbl_sort(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let tbl = check_arg(args, cx, "sort", 1)?;
    let len = lua_len(cx, tbl)?;
    if len <= 1 {
        return Ok(cx.undefined());
    }
    let comp = args.get(1).copied().filter(|&v| !matches!(cx.value_type_rooted(v), None | Some(ValueType::Undefined | ValueType::Null)));
    let mut items = Vec::with_capacity(len as usize);
    for i in 1..=len {
        items.push(tbl_get(cx, tbl, i)?);
    }
    sort_slice(cx, &mut items, comp)?;
    for (idx, item) in items.into_iter().enumerate() {
        tbl_set(cx, tbl, idx as i64 + 1, item)?;
    }
    Ok(cx.undefined())
}

fn sort_slice(cx: &mut NativeContext<'_>, items: &mut [RootId], comp: Option<RootId>) -> Result<(), RootedError> {
    const INSERTION_THRESHOLD: usize = 16;
    if items.len() <= INSERTION_THRESHOLD {
        return insertion_sort(cx, items, comp);
    }
    let pivot_idx = partition_slice(cx, items, comp)?;
    sort_slice(cx, &mut items[..pivot_idx], comp)?;
    sort_slice(cx, &mut items[pivot_idx + 1..], comp)
}

fn insertion_sort(cx: &mut NativeContext<'_>, items: &mut [RootId], comp: Option<RootId>) -> Result<(), RootedError> {
    for i in 1..items.len() {
        let mut j = i;
        while j > 0 && cmp_lt(cx, items[j], items[j - 1], comp)? {
            items.swap(j, j - 1);
            j -= 1;
        }
    }
    Ok(())
}

fn partition_slice(cx: &mut NativeContext<'_>, items: &mut [RootId], comp: Option<RootId>) -> Result<usize, RootedError> {
    let (mid, last) = (items.len() / MIDPOINT_DIVISOR, items.len() - 1);
    if cmp_lt(cx, items[mid], items[0], comp)? {
        items.swap(0, mid);
    }
    if cmp_lt(cx, items[last], items[mid], comp)? {
        items.swap(mid, last);
        if cmp_lt(cx, items[mid], items[0], comp)? {
            items.swap(0, mid);
        }
    }
    items.swap(mid, last - 1);
    let pivot = items[last - 1];
    let (mut i, mut j) = (0_usize, last - 1);
    loop {
        while { i += 1; i < last - 1 && cmp_lt(cx, items[i], pivot, comp)? } {}
        while { j = j.saturating_sub(1); j > 0 && cmp_lt(cx, pivot, items[j], comp)? } {}
        if i >= j {
            break;
        }
        items.swap(i, j);
    }
    items.swap(i, last - 1);
    Ok(i)
}

fn cmp_lt(cx: &mut NativeContext<'_>, a: RootId, b: RootId, comp: Option<RootId>) -> Result<bool, RootedError> {
    if let Some(f) = comp {
        let undef = cx.undefined();
        let res = cx.call_rooted(f, undef, &[a, b])?;
        return cx.truthy_rooted(res);
    }
    cx.greater_than_rooted(b, a)
}

pub(crate) fn host_tbl_pack(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let tbl = cx.create_indexed_table(args.len(), true);
    for (i, &val) in args.iter().enumerate() {
        let k = cx.exact_int64(i as i64 + 1);
        cx.raw_set(tbl, k, val)?;
    }
    let kn = cx.string_rooted("n");
    let vn = cx.exact_int64(args.len() as i64);
    cx.raw_set(tbl, kn, vn)?;
    Ok(tbl)
}

pub(crate) fn host_tbl_unpack(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let tbl = check_arg(args, cx, "unpack", 1)?;
    let i_start = args.get(1).copied().and_then(|v| to_lua_integer(cx, v)).unwrap_or(1);
    let i_end = match args.get(UNPACK_END_IDX).copied().filter(|&v| !matches!(cx.value_type_rooted(v), None | Some(ValueType::Undefined | ValueType::Null))) {
        Some(v) => to_lua_integer(cx, v).ok_or_else(|| bad_arg(cx, "unpack", ARG_3, "integer expected"))?,
        None => lua_len(cx, tbl)?,
    };
    if i_end < i_start {
        return cx.return_multiple(&[]);
    }
    let count = (i_end - i_start + 1) as usize;
    let mut vals = Vec::with_capacity(count);
    for idx in i_start..=i_end {
        vals.push(tbl_get(cx, tbl, idx)?);
    }
    cx.return_multiple(&vals)
}

pub(crate) fn host_tbl_move(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let a1 = check_arg(args, cx, "move", 1)?;
    let af = check_arg(args, cx, "move", ARG_2)?;
    let f = to_lua_integer(cx, af).ok_or_else(|| bad_arg(cx, "move", ARG_2, "integer"))?;
    let ae = check_arg(args, cx, "move", ARG_3)?;
    let e = to_lua_integer(cx, ae).ok_or_else(|| bad_arg(cx, "move", ARG_3, "integer"))?;
    let at = check_arg(args, cx, "move", ARG_4)?;
    let t = to_lua_integer(cx, at).ok_or_else(|| bad_arg(cx, "move", ARG_4, "integer"))?;
    let a2 = args.get(MOVE_DST_TBL_IDX).copied().filter(|&v| !matches!(cx.value_type_rooted(v), None | Some(ValueType::Undefined | ValueType::Null))).unwrap_or(a1);
    if e >= f {
        let count = e - f;
        if t <= f || t > e || !cx.raw_equal(a1, a2) {
            for offset in 0..=count {
                let v = tbl_get(cx, a1, f + offset)?;
                tbl_set(cx, a2, t + offset, v)?;
            }
        } else {
            for offset in (0..=count).rev() {
                let v = tbl_get(cx, a1, f + offset)?;
                tbl_set(cx, a2, t + offset, v)?;
            }
        }
    }
    Ok(a2)
}
