//! Lua 5.4 `io.*`, `os.*`, and `utf8.*` standard libraries.

use super::helpers::{alloc_lua_bytes, bad_arg, check_arg, coerce_bytes_arg, extract_lua_bytes, raise_msg, to_lua_integer};
use crate::lexer::push_extended_utf8;
use quench_runtime::{NativeContext, RootId, RootedError};
use std::io::Write;
use std::time::{SystemTime, UNIX_EPOCH};

pub(crate) fn install_io_os_utf8(
    cx: &mut NativeContext<'_>,
    globals: RootId,
) -> Result<(), RootedError> {
    install_io(cx, globals)?;
    install_os(cx, globals)?;
    install_utf8(cx, globals)
}

fn install_io(cx: &mut NativeContext<'_>, globals: RootId) -> Result<(), RootedError> {
    let io_tbl = cx.create_bare_object();
    for &(k, h) in &[
        ("write", "\0host:qlua_io_write"),
        ("flush", "\0host:qlua_io_flush"),
        ("read", "\0host:qlua_io_read"),
    ] {
        bind(cx, globals, io_tbl, k, h)?;
    }
    let stdout_tbl = cx.create_bare_object();
    bind(cx, globals, stdout_tbl, "write", "\0host:qlua_io_file_write")?;
    bind(cx, globals, stdout_tbl, "flush", "\0host:qlua_io_file_flush")?;
    let sk = cx.string_rooted("stdout");
    cx.raw_set(io_tbl, sk, stdout_tbl)?;
    set_global(cx, globals, "io", io_tbl)
}

fn install_os(cx: &mut NativeContext<'_>, globals: RootId) -> Result<(), RootedError> {
    let os_tbl = cx.create_bare_object();
    for &(k, h) in &[
        ("clock", "\0host:qlua_os_clock"),
        ("time", "\0host:qlua_os_time"),
        ("getenv", "\0host:qlua_os_getenv"),
        ("exit", "\0host:qlua_os_exit"),
    ] {
        bind(cx, globals, os_tbl, k, h)?;
    }
    set_global(cx, globals, "os", os_tbl)
}

fn install_utf8(cx: &mut NativeContext<'_>, globals: RootId) -> Result<(), RootedError> {
    let u8_tbl = cx.create_bare_object();
    for &(k, h) in &[
        ("char", "\0host:qlua_utf8_char"),
        ("len", "\0host:qlua_utf8_len"),
        ("codepoint", "\0host:qlua_utf8_codepoint"),
        ("codes", "\0host:qlua_utf8_codes"),
    ] {
        bind(cx, globals, u8_tbl, k, h)?;
    }
    set_global(cx, globals, "utf8", u8_tbl)
}

fn bind(cx: &mut NativeContext<'_>, g: RootId, t: RootId, k: &str, h: &str) -> Result<(), RootedError> {
    let kh = cx.string_rooted(h);
    let fv = cx.raw_get(g, kh);
    let kp = cx.string_rooted(k);
    cx.raw_set(t, kp, fv)
}

fn set_global(cx: &mut NativeContext<'_>, g: RootId, name: &str, val: RootId) -> Result<(), RootedError> {
    let k = cx.string_rooted(name);
    cx.raw_set(g, k, val)
}

fn write_args_to_stdout(cx: &mut NativeContext<'_>, args: &[RootId], arg_offset: usize) -> Result<(), RootedError> {
    let mut buf = Vec::new();
    for (idx, &arg) in args.iter().enumerate() {
        let bytes = coerce_bytes_arg(cx, arg, "write", idx + arg_offset + 1)?;
        buf.extend_from_slice(&bytes);
    }
    let stdout = std::io::stdout();
    let mut handle = stdout.lock();
    let _ = handle.write_all(&buf);
    Ok(())
}

pub(crate) fn host_io_write(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    write_args_to_stdout(cx, args, 0)?;
    let g = cx.global_object();
    let ik = cx.string_rooted("io");
    Ok(cx.raw_get(g, ik))
}

pub(crate) fn host_io_file_write(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    if let Some((&file, rest)) = args.split_first() {
        write_args_to_stdout(cx, rest, 1)?;
        return Ok(file);
    }
    Ok(cx.undefined())
}

pub(crate) fn host_io_flush(cx: &mut NativeContext<'_>, _this: RootId, _args: &[RootId]) -> Result<RootId, RootedError> {
    let ok = std::io::stdout().flush().is_ok();
    Ok(cx.boolean(ok))
}

pub(crate) fn host_io_read(cx: &mut NativeContext<'_>, _this: RootId, _args: &[RootId]) -> Result<RootId, RootedError> {
    let mut line = String::new();
    match std::io::stdin().read_line(&mut line) {
        Ok(0) | Err(_) => Ok(cx.undefined()),
        Ok(_) => {
            while line.ends_with(['\n', '\r']) {
                line.pop();
            }
            Ok(alloc_lua_bytes(cx, line.as_bytes()))
        }
    }
}

pub(crate) fn host_os_clock(cx: &mut NativeContext<'_>, _this: RootId, _args: &[RootId]) -> Result<RootId, RootedError> {
    let secs = super::elapsed_secs(cx);
    Ok(cx.float64(secs))
}

pub(crate) fn host_os_time(cx: &mut NativeContext<'_>, _this: RootId, _args: &[RootId]) -> Result<RootId, RootedError> {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    Ok(cx.exact_int64(secs))
}

pub(crate) fn host_os_getenv(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let name_v = check_arg(args, cx, "getenv", 1)?;
    let bytes = extract_lua_bytes(cx, name_v)?.ok_or_else(|| bad_arg(cx, "getenv", 1, "string expected"))?;
    let key = String::from_utf8_lossy(&bytes);
    match std::env::var_os(key.as_ref()) {
        Some(v) => Ok(alloc_lua_bytes(cx, v.to_string_lossy().as_bytes())),
        None => Ok(cx.undefined()),
    }
}

pub(crate) fn host_os_exit(_cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let code = args
        .first()
        .copied()
        .and_then(|v| to_lua_integer(_cx, v))
        .unwrap_or(0) as i32;
    std::process::exit(code);
}

const MAX_EXTENDED_UNICODE: i64 = 0x7FFF_FFFF;
const UTF8_END_ARG_IDX: usize = 2;
const UTF8_NEXT_ARG_POS: usize = 2;

pub(crate) fn host_utf8_char(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let mut out = Vec::new();
    for (idx, &a) in args.iter().enumerate() {
        let cp = to_lua_integer(cx, a).ok_or_else(|| bad_arg(cx, "char", idx + 1, "integer expected"))?;
        if !(0..=MAX_EXTENDED_UNICODE).contains(&cp) {
            return Err(bad_arg(cx, "char", idx + 1, "value out of range"));
        }
        push_extended_utf8(&mut out, cp as u32);
    }
    Ok(alloc_lua_bytes(cx, &out))
}

pub(crate) fn host_utf8_len(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let a1 = check_arg(args, cx, "len", 1)?;
    let s = extract_lua_bytes(cx, a1)?.ok_or_else(|| bad_arg(cx, "len", 1, "string expected"))?;
    let len = s.len() as i64;
    let i = resolve_pos(args.get(1).copied().and_then(|v| to_lua_integer(cx, v)).unwrap_or(1), len).clamp(1, len + 1) as usize;
    let j = resolve_pos(
        args.get(UTF8_END_ARG_IDX).copied().and_then(|v| to_lua_integer(cx, v)).unwrap_or(-1),
        len,
    )
    .clamp(0, len) as usize;
    if i > j + 1 || i - 1 > s.len() {
        return Ok(cx.exact_int64(0));
    }
    let slice = &s[i - 1..j];
    match std::str::from_utf8(slice) {
        Ok(text) => Ok(cx.exact_int64(text.chars().count() as i64)),
        Err(err) => {
            let u = cx.undefined();
            let pos = cx.exact_int64((i + err.valid_up_to()) as i64);
            cx.return_multiple(&[u, pos])
        }
    }
}

pub(crate) fn host_utf8_codepoint(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let a1 = check_arg(args, cx, "codepoint", 1)?;
    let s = extract_lua_bytes(cx, a1)?.ok_or_else(|| bad_arg(cx, "codepoint", 1, "string expected"))?;
    let len = s.len() as i64;
    let i = resolve_pos(args.get(1).copied().and_then(|v| to_lua_integer(cx, v)).unwrap_or(1), len).clamp(1, len + 1) as usize;
    let j = resolve_pos(
        args.get(UTF8_END_ARG_IDX).copied().and_then(|v| to_lua_integer(cx, v)).unwrap_or(i as i64),
        len,
    )
    .clamp(0, len) as usize;
    if i > j {
        return cx.return_multiple(&[]);
    }
    let text = std::str::from_utf8(&s[i - 1..j]).map_err(|_| raise_msg(cx, "invalid UTF-8 code"))?;
    let cps: Vec<RootId> = text.chars().map(|ch| cx.exact_int64(i64::from(ch as u32))).collect();
    cx.return_multiple(&cps)
}

pub(crate) fn host_utf8_codes(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let s = check_arg(args, cx, "codes", 1)?;
    let _ = extract_lua_bytes(cx, s)?.ok_or_else(|| bad_arg(cx, "codes", 1, "string expected"))?;
    let g = cx.global_object();
    let k = cx.string_rooted("\0host:qlua_utf8_next");
    let next_fn = cx.raw_get(g, k);
    let init = cx.exact_int64(0);
    cx.return_multiple(&[next_fn, s, init])
}

pub(crate) fn host_utf8_next(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let s_v = check_arg(args, cx, "utf8_next", 1)?;
    let s = extract_lua_bytes(cx, s_v)?.ok_or_else(|| bad_arg(cx, "utf8_next", 1, "string expected"))?;
    let pos_arg = check_arg(args, cx, "utf8_next", UTF8_NEXT_ARG_POS)?;
    let n = to_lua_integer(cx, pos_arg)
        .ok_or_else(|| bad_arg(cx, "utf8_next", UTF8_NEXT_ARG_POS, "integer expected"))?;
    let pos = if n <= 0 {
        0_usize
    } else {
        let idx = (n - 1) as usize;
        let ch_len = std::str::from_utf8(&s[idx..]).ok().and_then(|t| t.chars().next()).map_or(1, char::len_utf8);
        idx + ch_len
    };
    if pos >= s.len() {
        return Ok(cx.undefined());
    }
    let ch = std::str::from_utf8(&s[pos..])
        .ok()
        .and_then(|t| t.chars().next())
        .ok_or_else(|| raise_msg(cx, "invalid UTF-8 code"))?;
    let p_root = cx.exact_int64(pos as i64 + 1);
    let c_root = cx.exact_int64(i64::from(ch as u32));
    cx.return_multiple(&[p_root, c_root])
}

fn resolve_pos(pos: i64, len: i64) -> i64 {
    if pos >= 0 { pos } else { len + pos + 1 }
}
