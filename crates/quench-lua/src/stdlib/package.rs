//! Lua 5.4 `package` library and `require` loader (`package.loaded`, `package.preload`, `package.path`).

use super::helpers::{alloc_lua_bytes, check_arg, coerce_bytes_arg, extract_lua_bytes, raise_msg};
use crate::compiler::compile_chunk;
use quench_runtime::{NativeContext, RootId, RootedError, ValueType};
use std::path::Path;

const DEFAULT_PATH: &str = "./?.lua;./?/init.lua";
const PRELOADED_MODULES: &[&str] = &[
    "_G",
    "math",
    "string",
    "table",
    "coroutine",
    "io",
    "os",
    "utf8",
];

pub(crate) fn install_package(
    cx: &mut NativeContext<'_>,
    globals: RootId,
) -> Result<(), RootedError> {
    let pkg = cx.create_bare_object();
    let loaded = cx.create_bare_object();
    let preload = cx.create_bare_object();

    for &name in PRELOADED_MODULES {
        let key = cx.string_rooted(name);
        let val = cx.raw_get(globals, key);
        cx.raw_set(loaded, key, val)?;
    }
    let pkg_key = cx.string_rooted("package");
    cx.raw_set(loaded, pkg_key, pkg)?;

    set_field(cx, pkg, "loaded", loaded)?;
    set_field(cx, pkg, "preload", preload)?;
    let path_str = initial_package_path(cx);
    let path_val = cx.string_rooted(&path_str);
    set_field(cx, pkg, "path", path_val)?;
    cx.raw_set(globals, pkg_key, pkg)
}

fn set_field(
    cx: &mut NativeContext<'_>,
    table: RootId,
    name: &str,
    val: RootId,
) -> Result<(), RootedError> {
    let key = cx.string_rooted(name);
    cx.raw_set(table, key, val)
}

fn initial_package_path(cx: &mut NativeContext<'_>) -> String {
    match super::script_dir(cx) {
        Some(dir) if !dir.as_os_str().is_empty() && dir != Path::new(".") => {
            let d = dir.display();
            format!("{d}/?.lua;{d}/?/init.lua;{DEFAULT_PATH}")
        }
        _ => DEFAULT_PATH.to_owned(),
    }
}

fn is_lua_nil(cx: &NativeContext<'_>, val: RootId) -> bool {
    matches!(
        cx.value_type_rooted(val),
        None | Some(ValueType::Undefined | ValueType::Null)
    )
}

pub(crate) fn host_require(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let name_val = check_arg(args, cx, "require", 1)?;
    let name_bytes = coerce_bytes_arg(cx, name_val, "require", 1)?;
    let modname = String::from_utf8_lossy(&name_bytes).into_owned();
    let mod_key = alloc_lua_bytes(cx, &name_bytes);

    let pkg = get_package_table(cx)?;
    let loaded_k = cx.string_rooted("loaded");
    let loaded = cx.raw_get(pkg, loaded_k);
    let cached = cx.raw_get(loaded, mod_key);
    if !is_lua_nil(cx, cached) && cx.truthy_rooted(cached)? {
        return Ok(cached);
    }

    let result = load_module(cx, pkg, mod_key, &modname)?;
    record_loaded(cx, loaded, mod_key, result)
}

fn get_package_table(cx: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    let globals = cx.global_object();
    let pkg_k = cx.string_rooted("package");
    let pkg = cx.raw_get(globals, pkg_k);
    if is_lua_nil(cx, pkg) {
        return Err(raise_msg(cx, "'package' table missing"));
    }
    Ok(pkg)
}

fn load_module(
    cx: &mut NativeContext<'_>,
    pkg: RootId,
    mod_key: RootId,
    modname: &str,
) -> Result<RootId, RootedError> {
    let preload_k = cx.string_rooted("preload");
    let preload = cx.raw_get(pkg, preload_k);
    let loader = cx.raw_get(preload, mod_key);
    if cx.is_callable_rooted(loader)? {
        let undef = cx.undefined();
        let res = cx.call_rooted(loader, undef, &[mod_key])?;
        let _ = cx.take_extra_returns();
        return Ok(res);
    }

    let found = find_lua_file(cx, pkg, modname)?;
    let bytes =
        std::fs::read(&found).map_err(|e| raise_msg(cx, &format!("cannot open {found}: {e}")))?;
    let program = compile_chunk(&bytes, &format!("@{found}")).map_err(|e| raise_msg(cx, &e))?;
    let closure = cx.instantiate_program(program)?;
    let undef = cx.undefined();
    let path_root = cx.string_rooted(&found);
    let res = cx.call_rooted(closure, undef, &[mod_key, path_root])?;
    let _ = cx.take_extra_returns();
    Ok(res)
}

fn find_lua_file(
    cx: &mut NativeContext<'_>,
    pkg: RootId,
    modname: &str,
) -> Result<String, RootedError> {
    let path_k = cx.string_rooted("path");
    let path_val = cx.raw_get(pkg, path_k);
    let templates = match extract_lua_bytes(cx, path_val)? {
        Some(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        None => DEFAULT_PATH.to_owned(),
    };
    let rel = modname.replace('.', "/");
    for template in templates.split(';') {
        if template.is_empty() {
            continue;
        }
        let candidate = template.replace('?', &rel);
        if Path::new(&candidate).is_file() {
            return Ok(candidate);
        }
    }
    Err(raise_msg(cx, &format!("module '{modname}' not found")))
}

fn record_loaded(
    cx: &mut NativeContext<'_>,
    loaded: RootId,
    mod_key: RootId,
    result: RootId,
) -> Result<RootId, RootedError> {
    if !is_lua_nil(cx, result) {
        cx.raw_set(loaded, mod_key, result)?;
    } else {
        let existing = cx.raw_get(loaded, mod_key);
        if is_lua_nil(cx, existing) {
            let truth = cx.boolean(true);
            cx.raw_set(loaded, mod_key, truth)?;
        }
    }
    Ok(cx.raw_get(loaded, mod_key))
}

#[cfg(test)]
mod tests {
    use quench_runtime::JitMode;

    #[test]
    fn require_preload_loaded_and_missing_pcall() {
        let code = br##"
            package.preload["demo.mod"] = function(name)
                return { name = name, count = 42 }
            end
            local a = require("demo.mod")
            local b = require("demo.mod")
            assert(a == b and a.count == 42)
            local ok, err = pcall(require, "missing_mod_xyz")
            assert(not ok and type(err) == "string")
            assert(io.stdout:write("") == io.stdout)
            for _ = 1, 20 do
                assert(("abcdef"):sub(2, 2) == "b")
            end
            local function void_fn() end
            local function multi_fn() return 10, 20, 30 end
            assert(select("#", void_fn()) == 0)
            assert(select("#", multi_fn()) == 3)
            local x, y, z = multi_fn()
            assert(x == 10 and y == 20 and z == 30)
        "##;
        crate::execute_bytes(code, "=(test)", Vec::new(), JitMode::Interp).expect("lua pass");
    }

    #[test]
    fn nil_retained_and_record_empty_table_semantics() {
        let code = br##"
            local Proto = { tag = 1 }
            local mt = { __index = Proto }
            local obj = setmetatable({ x = 10, y = 20 }, mt)
            obj.x = nil
            Proto.unrelated = 7
            for _ = 1, 10 do assert(obj.x == nil and obj.y == 20 and obj.tag == 1) end
            Proto.x = 99
            for _ = 1, 10 do assert(obj.x == 99) end
            local m = {}
            function m:f() return self.v end
            m.v = 42
            m[1] = 7
            assert(m:f() == 42 and m[1] == 7 and #m == 1)
            local s = setmetatable({}, mt)
            s.y = 5
            assert(s.tag == 1 and s.y == 5)
        "##;
        crate::execute_bytes(code, "=(nil_record)", Vec::new(), JitMode::Interp).expect("lua pass");
    }
}
