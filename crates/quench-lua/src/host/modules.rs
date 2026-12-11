//! Lua module loader (`require`, `package.loaded`), CLI `arg`, `_VERSION`, `io.stdout`,
//! `bit32`, and `String.prototype` method bindings for direct Lua execution.

use super::{LuaHost, find_fn_id, stdlib};
use quench_runtime::{NativeContext, RootId, RootedError, ValueType};
use std::path::{Path, PathBuf};

const LUA_VERSION_STR: &str = "Lua 5.1";
const BIT_WIDTH: i32 = 32;
const STRING_PROTO_METHODS: &[&str] = &[
    "format", "len", "sub", "byte", "char", "rep", "lower", "upper", "reverse",
];

/// Installs `_VERSION`, `arg`, `package.loaded`, `io.stdout`, and `String.prototype` methods.
pub(super) fn install_lua_env(
    cx: &mut NativeContext<'_>,
    global: RootId,
) -> Result<(), RootedError> {
    let ver = cx.string_rooted(LUA_VERSION_STR);
    cx.set_named_property_rooted(global, "_VERSION", ver)?;
    install_arg(cx, global)?;
    install_package(cx, global)?;
    install_io_stdout(cx, global)?;
    install_string_proto_methods(cx, global)?;
    Ok(())
}

fn install_arg(cx: &mut NativeContext<'_>, global: RootId) -> Result<(), RootedError> {
    let (script, args) = {
        let host = cx.host_as::<LuaHost>();
        (host.script_name.clone(), host.cli_args.clone())
    };
    let mut elements = Vec::with_capacity(1 + args.len());
    elements.push(cx.string_rooted(&script));
    for arg in &args {
        elements.push(cx.string_rooted(arg));
    }
    let arr = cx.array_rooted(&elements)?;
    cx.set_named_property_rooted(global, "arg", arr)?;
    Ok(())
}

fn install_package(cx: &mut NativeContext<'_>, global: RootId) -> Result<(), RootedError> {
    let loaded = cx.null_object_rooted()?;
    let bit32 = cx.get_named_property_rooted(global, "bit32")?;
    cx.set_named_property_rooted(loaded, "bit", bit32)?;
    cx.set_named_property_rooted(loaded, "bit32", bit32)?;
    let retained = cx.retain(loaded)?;
    cx.host_as::<LuaHost>().package_loaded = Some(retained);
    let pkg = cx.null_object_rooted()?;
    cx.set_named_property_rooted(pkg, "loaded", loaded)?;
    cx.set_named_property_rooted(global, "package", pkg)?;
    Ok(())
}

fn install_io_stdout(cx: &mut NativeContext<'_>, global: RootId) -> Result<(), RootedError> {
    let io_tbl = cx.get_named_property_rooted(global, "io")?;
    let stdout = cx.null_object_rooted()?;
    let write_fn = cx.host_function(find_fn_id("io.stdout_write"))?;
    cx.set_named_property_rooted(stdout, "write", write_fn)?;
    cx.set_named_property_rooted(io_tbl, "stdout", stdout)?;
    Ok(())
}

fn install_string_proto_methods(
    cx: &mut NativeContext<'_>,
    global: RootId,
) -> Result<(), RootedError> {
    let string_ns = cx.get_named_property_rooted(global, "string")?;
    let proto = cx.string_prototype_rooted();
    for &name in STRING_PROTO_METHODS {
        let method = cx.get_named_property_rooted(string_ns, name)?;
        cx.set_named_property_rooted(proto, name, method)?;
    }
    Ok(())
}

/// Method callback for `io.stdout:write(...)` (skips `self` at index 0).
pub(super) fn io_stdout_write(
    cx: &mut NativeContext<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    stdlib::io_write(cx, this, args.get(1..).unwrap_or(&[]))
}

/// Lua `require(modname)`: lazily resolves, compiles, executes, and caches in `package.loaded`.
pub(super) fn lua_require(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let Some(&arg) = args.first() else {
        let msg = cx.string_rooted("bad argument #1 to 'require' (string expected)");
        return Err(cx.throw(msg));
    };
    let name = cx.to_string(arg)?;
    let loaded = cx
        .host_as::<LuaHost>()
        .package_loaded
        .ok_or_else(|| RootedError::host("package.loaded is unavailable"))?;
    let key = cx.string_rooted(&name);
    if cx.own_property_fields_rooted(loaded, key)?.is_some() {
        let cached = cx.get_property_rooted(loaded, key)?;
        if !matches!(cx.value_type_rooted(cached), Some(ValueType::Undefined)) {
            return Ok(cached);
        }
    }
    load_and_cache_module(cx, loaded, key, &name)
}

fn load_and_cache_module(
    cx: &mut NativeContext<'_>,
    loaded: RootId,
    key: RootId,
    name: &str,
) -> Result<RootId, RootedError> {
    let base_dir = cx.host_as::<LuaHost>().base_dir.clone();
    let Some(path) = resolve_module_path(&base_dir, name) else {
        let msg = cx.string_rooted(&format!("module '{name}' not found"));
        return Err(cx.throw(msg));
    };
    let path_str = path.to_string_lossy().into_owned();
    let source = std::fs::read(&path).map_err(|e| RootedError::host(format!("{path_str}: {e}")))?;
    let res = match cx.compile_and_execute_program_rooted(&path_str, |builder| {
        crate::lower::compile_lua_into(&source, &path_str, builder)
    })? {
        Ok(res) => res,
        Err(e) => {
            let msg = cx.string_rooted(&format!("{path_str}:{e}"));
            return Err(cx.throw(msg));
        }
    };
    let exported = if matches!(cx.value_type_rooted(res), Some(ValueType::Undefined)) {
        cx.boolean(true)
    } else {
        res
    };
    cx.set_property_rooted(loaded, key, exported, loaded)?;
    Ok(exported)
}

fn resolve_module_path(base_dir: &Path, name: &str) -> Option<PathBuf> {
    let rel = name.replace('.', "/");
    let candidates = [
        base_dir.join(format!("{rel}.lua")),
        base_dir.join(&rel).join("init.lua"),
        PathBuf::from(format!("{rel}.lua")),
        PathBuf::from(&rel).join("init.lua"),
    ];
    candidates.into_iter().find(|p| p.is_file())
}

fn to_u32(cx: &mut NativeContext<'_>, val: RootId) -> Result<u32, RootedError> {
    Ok((cx.to_number(val)? as i64) as u32)
}

fn fold_u32(
    cx: &mut NativeContext<'_>,
    args: &[RootId],
    init: u32,
    op: fn(u32, u32) -> u32,
) -> Result<RootId, RootedError> {
    let mut acc = init;
    for &arg in args {
        acc = op(acc, to_u32(cx, arg)?);
    }
    Ok(cx.number(f64::from(acc)))
}

pub(super) fn bit32_band(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    fold_u32(cx, args, u32::MAX, |a, b| a & b)
}

pub(super) fn bit32_bor(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    fold_u32(cx, args, 0, |a, b| a | b)
}

pub(super) fn bit32_bxor(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    fold_u32(cx, args, 0, |a, b| a ^ b)
}

pub(super) fn bit32_bnot(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let val = args.first().copied().unwrap_or_else(|| cx.undefined());
    let bits = !to_u32(cx, val)?;
    Ok(cx.number(f64::from(bits)))
}

fn shift_args(cx: &mut NativeContext<'_>, args: &[RootId]) -> Result<(u32, i32), RootedError> {
    let val_root = match args.first() {
        Some(&r) => r,
        None => cx.undefined(),
    };
    let disp_root = match args.get(1) {
        Some(&r) => r,
        None => cx.undefined(),
    };
    let val = to_u32(cx, val_root)?;
    let disp = cx.to_number(disp_root)? as i32;
    Ok((val, disp))
}

fn shift_u32(val: u32, disp: i32, right: bool) -> u32 {
    let effective = if right { disp } else { -disp };
    if effective >= BIT_WIDTH || effective <= -BIT_WIDTH {
        0
    } else if effective >= 0 {
        val >> (effective as u32)
    } else {
        val << ((-effective) as u32)
    }
}

pub(super) fn bit32_lshift(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let (val, disp) = shift_args(cx, args)?;
    Ok(cx.number(f64::from(shift_u32(val, disp, false))))
}

pub(super) fn bit32_rshift(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let (val, disp) = shift_args(cx, args)?;
    Ok(cx.number(f64::from(shift_u32(val, disp, true))))
}

pub(super) fn bit32_arshift(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let (val, disp) = shift_args(cx, args)?;
    let out = if disp < 0 {
        shift_u32(val, disp, true)
    } else if disp >= BIT_WIDTH {
        ((val as i32) >> (BIT_WIDTH - 1)) as u32
    } else {
        ((val as i32) >> (disp as u32)) as u32
    };
    Ok(cx.number(f64::from(out)))
}
