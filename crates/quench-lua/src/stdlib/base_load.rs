//! Lua 5.4 vararg `select` and dynamic chunk loading (`load`, `loadfile`, `dofile`).

use super::helpers::{alloc_lua_bytes, bad_arg, check_arg, extract_lua_bytes, opt_float_arg};
use crate::compiler::{compile_chunk, compile_chunk_with_custom_env};
use quench_runtime::{NativeContext, RootId, RootedError, ValueType};

const ARG_LOAD_ENV: usize = 3;

/// The global that binds `load`.
pub(crate) const LOAD_GLOBAL: &str = "load";
/// The name `load` gives a chunk when the call names none.
pub(crate) const LOAD_CHUNK_NAME: &str = "=(load)";
const ARG_FILE_ENV: usize = 2;

pub(crate) fn host_select(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let sel = check_arg(args, cx, "select", 1)?;
    let rest = &args[1..];
    if let Some(bytes) = extract_lua_bytes(cx, sel)?
        && bytes == b"#"
    {
        return Ok(cx.exact_int64(rest.len() as i64));
    }
    let Some(idx) = opt_float_arg(cx, sel)?.and_then(super::helpers::float_as_exact_i64) else {
        return Err(bad_arg(cx, "select", 1, "number expected"));
    };
    let len = rest.len() as i64;
    let resolved = if idx < 0 { len + idx + 1 } else { idx };
    if resolved < 1 {
        return Err(bad_arg(cx, "select", 1, "index out of range"));
    }
    if resolved > len {
        return cx.return_multiple(&[]);
    }
    cx.return_multiple(&rest[(resolved - 1) as usize..])
}

pub(crate) fn host_load(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let chunk = check_arg(args, cx, "load", 1)?;
    let bytes = if let Some(b) = extract_lua_bytes(cx, chunk)? {
        b
    } else if cx.is_callable_rooted(chunk)? {
        read_loader_chunks(cx, chunk)?
    } else {
        return Err(bad_arg(cx, "load", 1, "string or function expected"));
    };
    let chunkname = args
        .get(1)
        .and_then(|&r| extract_lua_bytes(cx, r).ok().flatten())
        .map_or_else(|| LOAD_CHUNK_NAME.to_owned(), |b| String::from_utf8_lossy(&b).into_owned());
    let custom_env = args.get(ARG_LOAD_ENV).copied();
    let compiled = if custom_env.is_some() {
        compile_chunk_with_custom_env(&bytes, &chunkname)
    } else {
        compile_chunk(&bytes, &chunkname)
    };
    let Ok(program) = compiled else {
        let u = cx.undefined();
        let e = cx.string_rooted(&compiled.expect_err("err checked"));
        return cx.return_multiple(&[u, e]);
    };
    let closure = cx.instantiate_program(program)?;
    if let Some(env) = custom_env {
        let undef = cx.undefined();
        return cx.call_rooted(closure, undef, &[env]);
    }
    Ok(closure)
}

fn read_loader_chunks(cx: &mut NativeContext<'_>, loader: RootId) -> Result<Vec<u8>, RootedError> {
    let mut out = Vec::new();
    let undef = cx.undefined();
    loop {
        let part = cx.call_rooted(loader, undef, &[])?;
        let Some(bytes) = extract_lua_bytes(cx, part)? else {
            break;
        };
        if bytes.is_empty() {
            break;
        }
        out.extend_from_slice(&bytes);
    }
    Ok(out)
}

pub(crate) fn host_loadfile(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let path_val = args
        .first()
        .copied()
        .ok_or_else(|| bad_arg(cx, "loadfile", 1, "string expected"))?;
    let Some(path_bytes) = extract_lua_bytes(cx, path_val)? else {
        return Err(bad_arg(cx, "loadfile", 1, "string expected"));
    };
    let path = String::from_utf8_lossy(&path_bytes).into_owned();
    let Ok(data) = std::fs::read(&path) else {
        let u = cx.undefined();
        let msg = cx.string_rooted(&format!("cannot open {path}"));
        return cx.return_multiple(&[u, msg]);
    };
    let src_root = alloc_lua_bytes(cx, &data);
    let name_root = cx.string_rooted(&format!("@{path}"));
    let mut call_args = vec![src_root, name_root];
    if let Some(&mode) = args.get(1) {
        call_args.push(mode);
    }
    if let Some(&env) = args.get(ARG_FILE_ENV) {
        call_args.push(env);
    }
    let undef = cx.undefined();
    host_load(cx, undef, &call_args)
}

pub(crate) fn host_dofile(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let undef = cx.undefined();
    let loaded = host_loadfile(cx, undef, args)?;
    let extra = cx.take_extra_returns();
    if matches!(
        cx.value_type_rooted(loaded),
        None | Some(ValueType::Undefined | ValueType::Null)
    ) && let Some(&err) = extra.first()
    {
        return Err(cx.throw(err));
    }
    let undef = cx.undefined();
    let first = cx.call_rooted(loaded, undef, &[])?;
    let ret_extra = cx.take_extra_returns();
    let mut vals = vec![first];
    vals.extend(ret_extra);
    cx.return_multiple(&vals)
}
