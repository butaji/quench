//! Lua 5.4 base library (`print`, `type`, `tostring`, `tonumber`, `pairs`, `ipairs`, `next`, `pcall`, etc.).

use super::helpers::{
    ARG_2, ARG_3, LuaNum, alloc_lua_bytes, bad_arg, check_arg, extract_lua_bytes, format_lua_float,
    lookup_meta_field, lua_type_name, opt_float_arg, raise_msg,
};
use crate::lexer::parse_lua_number_str;
use crate::compiler::INTERNAL_HELPER_PREFIX;
use quench_runtime::staged::host_rows::{HostRow, NumberParser};
use quench_runtime::{NativeContext, RootId, RootedError, ValueType};
use std::io::Write;

const HEX_BASE_MIN: i64 = 2;
const HEX_BASE_MAX: i64 = 36;

pub(super) const PRINT_ROW: HostRow = HostRow::AsciiLine;

pub(crate) fn host_print(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    if let &[value] = args
        && cx.value_type_rooted(value) == Some(ValueType::String)
        && lookup_meta_field(cx, value, "__tostring").is_none()
        && super::helpers::with_lua_bytes(cx, value, |bytes| {
            if !PRINT_ROW.ascii_line(args, |_| bytes.is_ascii()) {
                return false;
            }
            let mut out = std::io::stdout().lock();
            let _ = out.write_all(bytes).and_then(|()| out.write_all(b"\n"));
            true
        })? == Some(true)
    {
        return Ok(cx.undefined());
    }
    let mut out = Vec::new();
    for (idx, &arg) in args.iter().enumerate() {
        if idx > 0 {
            out.push(b'\t');
        }
        let s = tostring_bytes(cx, arg)?;
        out.extend_from_slice(&s);
    }
    out.push(b'\n');
    let stdout = std::io::stdout();
    let mut handle = stdout.lock();
    let _ = handle.write_all(&out);
    Ok(cx.undefined())
}

pub(crate) fn tostring_bytes(cx: &mut NativeContext<'_>, val: RootId) -> Result<Vec<u8>, RootedError> {
    if let Some(hook) = lookup_meta_field(cx, val, "__tostring") {
        let undef = cx.undefined();
        let res = cx.call_rooted(hook, undef, &[val])?;
        if let Some(bytes) = extract_lua_bytes(cx, res)? {
            return Ok(bytes);
        }
        return Err(raise_msg(cx, "'__tostring' must return a string"));
    }
    if let Some(bytes) = extract_lua_bytes(cx, val)? {
        return Ok(bytes);
    }
    if let Some(i) = cx.from_exact_int64(val) {
        return Ok(i.to_string().into_bytes());
    }
    match cx.value_type_rooted(val) {
        Some(ValueType::Undefined | ValueType::Null) | None => Ok(b"nil".to_vec()),
        Some(ValueType::Boolean) => Ok(if cx.truthy_rooted(val)? { b"true".to_vec() } else { b"false".to_vec() }),
        Some(ValueType::Number) => Ok(format_lua_float(cx.to_number(val)?).into_bytes()),
        Some(_) => {
            let kind = lua_type_name(cx, val);
            let name_prefix = meta_name_prefix(cx, val)?.unwrap_or_else(|| kind.to_owned());
            let ptr = cx.heap_identity_rooted(val).unwrap_or(0);
            Ok(format!("{name_prefix}: 0x{ptr:x}").into_bytes())
        }
    }
}

fn meta_name_prefix(cx: &mut NativeContext<'_>, val: RootId) -> Result<Option<String>, RootedError> {
    let Some(name_val) = lookup_meta_field(cx, val, "__name") else {
        return Ok(None);
    };
    Ok(extract_lua_bytes(cx, name_val)?.map(|b| String::from_utf8_lossy(&b).into_owned()))
}

pub(crate) fn host_tostring(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let val = check_arg(args, cx, "tostring", 1)?;
    let bytes = tostring_bytes(cx, val)?;
    Ok(alloc_lua_bytes(cx, &bytes))
}

pub(super) static NUMBER_PARSER: NumberParser = NumberParser {
    convert: parse_lua_number_str,
    grammar: Some(&crate::lexer::NUMERAL),
};

pub(crate) fn host_tonumber(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let val = check_arg(args, cx, "tonumber", 1)?;
    if NUMBER_PARSER.default_argument(args, |&base| {
        matches!(cx.value_type_rooted(base), None | Some(ValueType::Undefined | ValueType::Null))
    }).is_some() {
        if cx.is_exact_integer(val) {
            return Ok(val);
        }
        if cx.value_type_rooted(val) == Some(ValueType::Number) {
            return Ok(val);
        }
        if let Some(bytes) = extract_lua_bytes(cx, val)? {
            let s = String::from_utf8_lossy(&bytes);
            if let Some(num) = NUMBER_PARSER.parse(&s) {
                return Ok(match num {
                    LuaNum::Int(i) => cx.exact_int64(i),
                    LuaNum::Float(f) => cx.float64(f),
                });
            }
        }
        return Ok(cx.undefined());
    }
    tonumber_with_base(cx, val, args[1])
}

fn tonumber_with_base(cx: &mut NativeContext<'_>, val: RootId, base_val: RootId) -> Result<RootId, RootedError> {
    let Some(base) = opt_float_arg(cx, base_val)?.and_then(super::helpers::float_as_exact_i64) else {
        return Err(bad_arg(cx, "tonumber", ARG_2, "number has no integer representation"));
    };
    if !(HEX_BASE_MIN..=HEX_BASE_MAX).contains(&base) {
        return Err(bad_arg(cx, "tonumber", ARG_2, "base out of range"));
    }
    let Some(bytes) = extract_lua_bytes(cx, val)? else {
        return Err(bad_arg(cx, "tonumber", 1, "string expected"));
    };
    let text = String::from_utf8_lossy(&bytes);
    match parse_radix_int(text.trim(), base as u32) {
        Some(i) => Ok(cx.exact_int64(i)),
        None => Ok(cx.undefined()),
    }
}

fn parse_radix_int(trimmed: &str, radix: u32) -> Option<i64> {
    let (neg, body) = if let Some(r) = trimmed.strip_prefix('-') {
        (true, r)
    } else if let Some(r) = trimmed.strip_prefix('+') {
        (false, r)
    } else {
        (false, trimmed)
    };
    if body.is_empty() {
        return None;
    }
    let u = u64::from_str_radix(body, radix).ok()?;
    Some(if neg { (u as i64).wrapping_neg() } else { u as i64 })
}

pub(crate) fn host_type(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let val = check_arg(args, cx, "type", 1)?;
    Ok(cx.string_rooted(lua_type_name(cx, val)))
}

pub(crate) fn host_assert(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let cond = check_arg(args, cx, "assert", 1)?;
    if cx.truthy_rooted(cond)? {
        return cx.return_multiple(args);
    }
    if let Some(&err) = args.get(1) {
        return Err(cx.throw(err));
    }
    Err(raise_msg(cx, "assertion failed!"))
}

pub(crate) fn host_error(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let err = args.first().copied().unwrap_or_else(|| cx.undefined());
    let level = parse_error_level(cx, args.get(1).copied())?;
    let val = if level > 0 && cx.value_type_rooted(err) == Some(ValueType::String) {
        prefix_error_location(cx, err, level as usize)?
    } else {
        err
    };
    Err(cx.throw(val))
}

fn parse_error_level(cx: &mut NativeContext<'_>, arg: Option<RootId>) -> Result<i64, RootedError> {
    let Some(lvl_val) = arg.filter(|&v| !matches!(cx.value_type_rooted(v), None | Some(ValueType::Undefined | ValueType::Null))) else {
        return Ok(1);
    };
    super::helpers::to_lua_integer(cx, lvl_val)
        .ok_or_else(|| bad_arg(cx, "error", ARG_2, "number expected"))
}

/// The location `error` puts before a message raised at `line` of chunk `source` (lua5.4 `luaL_where`): the chunk's
/// short name, then the line.
pub fn error_location(source: &str, line: u32) -> String {
    let short_src = if let Some(s) = source.strip_prefix('=') {
        s.to_owned()
    } else if let Some(s) = source.strip_prefix(crate::FILE_CHUNK_PREFIX) {
        s.to_owned()
    } else {
        format!("[string \"{source}\"]")
    };
    format!("{short_src}:{line}: ")
}

fn prefix_error_location(cx: &mut NativeContext<'_>, err: RootId, level: usize) -> Result<RootId, RootedError> {
    let Some((src, line, _)) = cx.caller_source_location(level) else {
        return Ok(err);
    };
    let Some(msg_bytes) = extract_lua_bytes(cx, err)? else {
        return Ok(err);
    };
    let prefix = error_location(&src, line);
    let mut out = Vec::with_capacity(prefix.len() + msg_bytes.len());
    out.extend_from_slice(prefix.as_bytes());
    out.extend_from_slice(&msg_bytes);
    Ok(alloc_lua_bytes(cx, &out))
}

pub(crate) fn host_rawget(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let tbl = check_table(args, cx, "rawget", 1)?;
    let key = check_arg(args, cx, "rawget", ARG_2)?;
    Ok(cx.raw_get(tbl, key))
}

pub(crate) fn host_rawset(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let tbl = check_table(args, cx, "rawset", 1)?;
    let key = check_arg(args, cx, "rawset", ARG_2)?;
    let val = check_arg(args, cx, "rawset", ARG_3)?;
    cx.raw_set(tbl, key, val)?;
    Ok(tbl)
}

pub(crate) fn host_rawequal(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let a = check_arg(args, cx, "rawequal", 1)?;
    let b = check_arg(args, cx, "rawequal", ARG_2)?;
    Ok(cx.boolean(cx.raw_equal(a, b)))
}

pub(crate) fn host_rawlen(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let val = check_arg(args, cx, "rawlen", 1)?;
    if matches!(cx.value_type_rooted(val), Some(ValueType::String | ValueType::Object)) {
        return Ok(cx.exact_int64(cx.raw_len(val)));
    }
    Err(bad_arg(cx, "rawlen", 1, "table or string expected"))
}

pub(crate) fn host_setmetatable(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let tbl = check_table(args, cx, "setmetatable", 1)?;
    let mt = check_arg(args, cx, "setmetatable", ARG_2)?;
    if lookup_meta_field(cx, tbl, "__metatable").is_some() {
        return Err(raise_msg(cx, "cannot change a protected metatable"));
    }
    let mt_kind = cx.value_type_rooted(mt);
    if !matches!(mt_kind, Some(ValueType::Undefined | ValueType::Null | ValueType::Object)) {
        return Err(bad_arg(cx, "setmetatable", ARG_2, "nil or table expected"));
    }
    cx.set_meta_descriptor(tbl, mt)?;
    Ok(tbl)
}

pub(crate) fn host_getmetatable(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let val = check_arg(args, cx, "getmetatable", 1)?;
    let mt = cx.get_meta_descriptor(val);
    if matches!(cx.value_type_rooted(mt), None | Some(ValueType::Undefined | ValueType::Null)) {
        return Ok(cx.undefined());
    }
    if let Some(protected) = lookup_meta_field(cx, val, "__metatable") {
        return Ok(protected);
    }
    Ok(mt)
}

pub(crate) fn host_next(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let tbl = check_table(args, cx, "next", 1)?;
    let mut key = args.get(1).copied().unwrap_or_else(|| cx.undefined());
    let g_obj = cx.global_object();
    let is_global = cx.raw_equal(tbl, g_obj);
    loop {
        let Some((next_k, next_v)) = cx.next_entry(tbl, key)? else {
            return Ok(cx.undefined());
        };
        if is_global && is_internal_key(cx, next_k) {
            key = next_k;
            continue;
        }
        return cx.return_multiple(&[next_k, next_v]);
    }
}

fn is_internal_key(cx: &mut NativeContext<'_>, key: RootId) -> bool {
    cx.string_text(key)
        .ok()
        .flatten()
        .is_some_and(|s| s.starts_with(INTERNAL_HELPER_PREFIX))
}

pub(crate) fn host_pairs(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let tbl = check_arg(args, cx, "pairs", 1)?;
    if let Some(hook) = lookup_meta_field(cx, tbl, "__pairs") {
        let undef = cx.undefined();
        let first = cx.call_rooted(hook, undef, &[tbl])?;
        let mut vals = vec![first];
        vals.extend(cx.take_extra_returns());
        return cx.return_multiple(&vals);
    }
    let next_fn = lookup_global_fn(cx, "next")?;
    let undef = cx.undefined();
    cx.return_multiple(&[next_fn, tbl, undef])
}

pub(crate) fn host_ipairs(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let tbl = check_arg(args, cx, "ipairs", 1)?;
    let step_fn = lookup_global_fn(cx, "\0host:qlua_ipairs_next")?;
    let zero = cx.exact_int64(0);
    cx.return_multiple(&[step_fn, tbl, zero])
}

fn check_table(args: &[RootId], cx: &mut NativeContext<'_>, name: &str, idx: usize) -> Result<RootId, RootedError> {
    let val = check_arg(args, cx, name, idx)?;
    if cx.is_object_rooted(val)? && !cx.is_callable_rooted(val)? && !cx.is_coroutine_rooted(val) {
        return Ok(val);
    }
    Err(bad_arg(cx, name, idx, "table expected"))
}

fn lookup_global_fn(cx: &mut NativeContext<'_>, name: &str) -> Result<RootId, RootedError> {
    let g = cx.global_object();
    let key = cx.string_rooted(name);
    Ok(cx.raw_get(g, key))
}
