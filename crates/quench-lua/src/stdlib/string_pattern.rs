//! Lua 5.4 pattern matcher (`find`, `match`, `gmatch`, `gsub`).

use super::helpers::{
    ARG_2, ARG_3, alloc_lua_bytes, bad_arg, check_arg, extract_lua_bytes, raise_msg, to_lua_integer,
};
use super::string_pattern_engine::{CAP_POSITION, CAP_UNFINISHED, MatchState};
use quench_runtime::{NativeContext, RootId, RootedError, ValueType};

const ARG_IDX_INIT: usize = 2;
const ARG_IDX_PLAIN_OR_MAX: usize = 3;
const FIND_SPAN_SLOTS: usize = 2;
const GMATCH_STATE_SLOTS: usize = 3;
const GMATCH_POS_SLOT: i64 = 2;

pub(crate) fn host_str_find(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    str_find_aux(cx, args, true)
}

pub(crate) fn host_str_match(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    str_find_aux(cx, args, false)
}

fn str_find_aux(
    cx: &mut NativeContext<'_>,
    args: &[RootId],
    is_find: bool,
) -> Result<RootId, RootedError> {
    let fname = if is_find { "find" } else { "match" };
    let a1 = check_arg(args, cx, fname, 1)?;
    let s = extract_lua_bytes(cx, a1)?.ok_or_else(|| bad_arg(cx, fname, 1, "string"))?;
    let a2 = check_arg(args, cx, fname, ARG_2)?;
    let p = extract_lua_bytes(cx, a2)?.ok_or_else(|| bad_arg(cx, fname, ARG_2, "string"))?;
    let init_arg = args
        .get(ARG_IDX_INIT)
        .copied()
        .and_then(|v| to_lua_integer(cx, v))
        .unwrap_or(1);
    let init = pos_relative(init_arg, s.len()).min(s.len());
    let plain = is_find
        && args
            .get(ARG_IDX_PLAIN_OR_MAX)
            .copied()
            .map(|v| cx.truthy_rooted(v))
            .transpose()?
            .unwrap_or(false);
    if plain || (!is_find && p.is_empty()) {
        return finish_plain_find(cx, &s, &p, init, is_find);
    }
    search_pattern(cx, &s, &p, init, is_find)
}

fn finish_plain_find(
    cx: &mut NativeContext<'_>,
    s: &[u8],
    p: &[u8],
    init: usize,
    is_find: bool,
) -> Result<RootId, RootedError> {
    let Some(found) = find_plain(&s[init..], p) else {
        return Ok(cx.undefined());
    };
    if !is_find {
        return Ok(alloc_lua_bytes(cx, p));
    }
    let start = cx.exact_int64((init + found + 1) as i64);
    let end = cx.exact_int64((init + found + p.len()) as i64);
    cx.return_multiple(&[start, end])
}

fn search_pattern(
    cx: &mut NativeContext<'_>,
    s: &[u8],
    p: &[u8],
    init: usize,
    is_find: bool,
) -> Result<RootId, RootedError> {
    let anchor = p.first() == Some(&b'^');
    let pat_body = if anchor { &p[1..] } else { p };
    let mut s_pos = init;
    loop {
        let mut ms = MatchState {
            src: s,
            pat: pat_body,
            caps: Vec::new(),
            depth: 0,
        };
        if let Some(end_pos) = ms.match_pat(s_pos, 0)? {
            return finish_find_match(cx, &ms, s_pos, end_pos, is_find);
        }
        if anchor || s_pos >= s.len() {
            return Ok(cx.undefined());
        }
        s_pos += 1;
    }
}

fn finish_find_match(
    cx: &mut NativeContext<'_>,
    ms: &MatchState<'_>,
    start: usize,
    end: usize,
    is_find: bool,
) -> Result<RootId, RootedError> {
    let cap_vals = collect_captures(cx, ms, start, end)?;
    if is_find {
        let mut out = Vec::with_capacity(FIND_SPAN_SLOTS + ms.caps.len());
        out.push(cx.exact_int64(start as i64 + 1));
        out.push(cx.exact_int64(end as i64));
        if !ms.caps.is_empty() {
            out.extend(cap_vals);
        }
        return cx.return_multiple(&out);
    }
    cx.return_multiple(&cap_vals)
}

pub(crate) fn host_str_gmatch(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let s = check_arg(args, cx, "gmatch", 1)?;
    let p = check_arg(args, cx, "gmatch", ARG_2)?;
    let _ = extract_lua_bytes(cx, s)?.ok_or_else(|| bad_arg(cx, "gmatch", 1, "string expected"))?;
    let _ =
        extract_lua_bytes(cx, p)?.ok_or_else(|| bad_arg(cx, "gmatch", ARG_2, "string expected"))?;
    let init = args
        .get(ARG_IDX_INIT)
        .copied()
        .and_then(|v| to_lua_integer(cx, v))
        .unwrap_or(1);
    let state = cx.create_indexed_table(GMATCH_STATE_SLOTS, false);
    let k0 = cx.exact_int64(0);
    let k1 = cx.exact_int64(1);
    let k2 = cx.exact_int64(GMATCH_POS_SLOT);
    let pos_v = cx.exact_int64(init - 1);
    cx.raw_set(state, k0, s)?;
    cx.raw_set(state, k1, p)?;
    cx.raw_set(state, k2, pos_v)?;
    cx.host_function_with_data(super::GMATCH_NEXT_ID, state)
}

pub(crate) fn host_str_gmatch_next(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    _args: &[RootId],
) -> Result<RootId, RootedError> {
    let state = cx.host_function_data()?;
    let k0 = cx.exact_int64(0);
    let k1 = cx.exact_int64(1);
    let k2 = cx.exact_int64(GMATCH_POS_SLOT);
    let v0 = cx.raw_get(state, k0);
    let s = extract_lua_bytes(cx, v0)?.unwrap_or_default();
    let v1 = cx.raw_get(state, k1);
    let p = extract_lua_bytes(cx, v1)?.unwrap_or_default();
    let v2 = cx.raw_get(state, k2);
    let start_pos = cx.from_exact_int64(v2).unwrap_or(0).max(0) as usize;
    step_gmatch(cx, state, k2, &s, &p, start_pos)
}

fn step_gmatch(
    cx: &mut NativeContext<'_>,
    state: RootId,
    pos_key: RootId,
    s: &[u8],
    p: &[u8],
    start_pos: usize,
) -> Result<RootId, RootedError> {
    let anchor = p.first() == Some(&b'^');
    let pat_body = if anchor { &p[1..] } else { p };
    let mut pos = start_pos;
    while pos <= s.len() {
        let mut ms = MatchState {
            src: s,
            pat: pat_body,
            caps: Vec::new(),
            depth: 0,
        };
        if let Some(end_pos) = ms.match_pat(pos, 0)? {
            let next_pos = if end_pos == pos { end_pos + 1 } else { end_pos };
            let next_v = cx.exact_int64(next_pos as i64);
            cx.raw_set(state, pos_key, next_v)?;
            let cap_vals = collect_captures(cx, &ms, pos, end_pos)?;
            return cx.return_multiple(&cap_vals);
        }
        if anchor || pos >= s.len() {
            break;
        }
        pos += 1;
    }
    Ok(cx.undefined())
}

pub(crate) fn host_str_gsub(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let a1 = check_arg(args, cx, "gsub", 1)?;
    let s = extract_lua_bytes(cx, a1)?.ok_or_else(|| bad_arg(cx, "gsub", 1, "string"))?;
    let a2 = check_arg(args, cx, "gsub", ARG_2)?;
    let p = extract_lua_bytes(cx, a2)?.ok_or_else(|| bad_arg(cx, "gsub", ARG_2, "string"))?;
    let repl = check_arg(args, cx, "gsub", ARG_3)?;
    let max_n = args
        .get(ARG_IDX_PLAIN_OR_MAX)
        .copied()
        .and_then(|v| to_lua_integer(cx, v))
        .unwrap_or(i64::MAX);
    let mut out = Vec::with_capacity(s.len());
    let n = run_gsub_loop(cx, &s, &p, repl, max_n, &mut out)?;
    let res_s = alloc_lua_bytes(cx, &out);
    let res_n = cx.exact_int64(n);
    cx.return_multiple(&[res_s, res_n])
}

fn run_gsub_loop(
    cx: &mut NativeContext<'_>,
    s: &[u8],
    p: &[u8],
    repl: RootId,
    max_n: i64,
    out: &mut Vec<u8>,
) -> Result<i64, RootedError> {
    let anchor = p.first() == Some(&b'^');
    let pat_body = if anchor { &p[1..] } else { p };
    let (mut n, mut pos, mut last_end) = (0_i64, 0_usize, None::<usize>);
    while n < max_n && pos <= s.len() {
        if let Some(end_pos) = try_gsub_match(cx, s, pat_body, pos, last_end, repl, out)? {
            n += 1;
            last_end = Some(end_pos);
            pos = end_pos;
        } else if !anchor && pos < s.len() {
            out.push(s[pos]);
            pos += 1;
            continue;
        }
        if anchor || pos >= s.len() {
            break;
        }
    }
    if pos < s.len() {
        out.extend_from_slice(&s[pos..]);
    }
    Ok(n)
}

fn try_gsub_match(
    cx: &mut NativeContext<'_>,
    s: &[u8],
    pat_body: &[u8],
    pos: usize,
    last_end: Option<usize>,
    repl: RootId,
    out: &mut Vec<u8>,
) -> Result<Option<usize>, RootedError> {
    let mut ms = MatchState {
        src: s,
        pat: pat_body,
        caps: Vec::new(),
        depth: 0,
    };
    let Some(end_pos) = ms.match_pat(pos, 0)? else {
        return Ok(None);
    };
    if last_end == Some(end_pos) {
        return Ok(None);
    }
    apply_gsub_repl(cx, &ms, pos, end_pos, repl, out)?;
    Ok(Some(end_pos))
}

fn apply_gsub_repl(
    cx: &mut NativeContext<'_>,
    ms: &MatchState<'_>,
    start: usize,
    end: usize,
    repl: RootId,
    out: &mut Vec<u8>,
) -> Result<(), RootedError> {
    if let Some(r_bytes) = extract_lua_bytes(cx, repl)? {
        expand_repl_str(cx, ms, start, end, &r_bytes, out)
    } else if cx.is_callable_rooted(repl)? {
        let cap_vals = collect_captures(cx, ms, start, end)?;
        let undef = cx.undefined();
        let ret = cx.call_rooted(repl, undef, &cap_vals)?;
        append_repl_value(cx, ret, &ms.src[start..end], out)
    } else if cx.is_object_rooted(repl)? {
        let caps = collect_captures(cx, ms, start, end)?;
        let key = caps.first().copied().unwrap_or_else(|| cx.undefined());
        let val = cx.raw_get(repl, key);
        append_repl_value(cx, val, &ms.src[start..end], out)
    } else {
        Err(bad_arg(cx, "gsub", ARG_3, "string/function/table expected"))
    }
}

fn append_repl_value(
    cx: &mut NativeContext<'_>,
    val: RootId,
    fallback: &[u8],
    out: &mut Vec<u8>,
) -> Result<(), RootedError> {
    if matches!(
        cx.value_type_rooted(val),
        None | Some(ValueType::Undefined | ValueType::Null | ValueType::Boolean)
    ) && !cx.truthy_rooted(val)?
    {
        out.extend_from_slice(fallback);
        return Ok(());
    }
    if let Some(bytes) = extract_lua_bytes(cx, val)? {
        out.extend_from_slice(&bytes);
        return Ok(());
    }
    if let Some(i) = cx.from_exact_int64(val) {
        out.extend_from_slice(i.to_string().as_bytes());
        return Ok(());
    }
    Err(raise_msg(cx, "invalid replacement value"))
}

fn expand_repl_str(
    cx: &mut NativeContext<'_>,
    ms: &MatchState<'_>,
    start: usize,
    end: usize,
    r: &[u8],
    out: &mut Vec<u8>,
) -> Result<(), RootedError> {
    let mut i = 0;
    while i < r.len() {
        if r[i] != b'%' {
            out.push(r[i]);
            i += 1;
            continue;
        }
        i += 1;
        let Some(&next) = r.get(i) else {
            return Err(raise_msg(cx, "invalid use of '%' in replacement string"));
        };
        i += 1;
        push_repl_escape(cx, ms, start, end, next, out)?;
    }
    Ok(())
}

fn push_repl_escape(
    cx: &mut NativeContext<'_>,
    ms: &MatchState<'_>,
    start: usize,
    end: usize,
    next: u8,
    out: &mut Vec<u8>,
) -> Result<(), RootedError> {
    if next == b'%' {
        out.push(b'%');
    } else if next == b'0' {
        out.extend_from_slice(&ms.src[start..end]);
    } else if next.is_ascii_digit() {
        let idx = (next - b'1') as usize;
        let cap = ms
            .caps
            .get(idx)
            .ok_or_else(|| raise_msg(cx, "invalid capture index"))?;
        if cap.len == CAP_POSITION {
            out.extend_from_slice((cap.init + 1).to_string().as_bytes());
        } else if cap.len >= 0 {
            out.extend_from_slice(&ms.src[cap.init..cap.init + cap.len as usize]);
        }
    } else {
        out.push(next);
    }
    Ok(())
}

fn collect_captures(
    cx: &mut NativeContext<'_>,
    ms: &MatchState<'_>,
    start: usize,
    end: usize,
) -> Result<Vec<RootId>, RootedError> {
    if ms.caps.is_empty() {
        return Ok(vec![alloc_lua_bytes(cx, &ms.src[start..end])]);
    }
    let mut vals = Vec::with_capacity(ms.caps.len());
    for cap in &ms.caps {
        if cap.len == CAP_UNFINISHED {
            return Err(raise_msg(cx, "unfinished capture"));
        }
        if cap.len == CAP_POSITION {
            vals.push(cx.exact_int64(cap.init as i64 + 1));
        } else {
            let slice = &ms.src[cap.init..cap.init + cap.len as usize];
            vals.push(alloc_lua_bytes(cx, slice));
        }
    }
    Ok(vals)
}

fn pos_relative(pos: i64, len: usize) -> usize {
    if pos >= 1 {
        (pos - 1) as usize
    } else if pos == 0 {
        0
    } else {
        let p = len as i64 + pos;
        p.max(0) as usize
    }
}

fn find_plain(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() {
        return Some(0);
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}
