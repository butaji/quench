//! Lua 5.4 `package` library: `require` over `package.loaded`, `package.preload` and the
//! `package.path` file searcher (lua 5.4 manual §6.3).

use super::base_load::host_loadfile;
use super::helpers::{alloc_lua_bytes, bad_arg, check_arg, extract_lua_bytes, raise_msg};
use quench_runtime::{NativeContext, RootId, RootedError, ValueType};
use std::path::Path;

/// The file searcher's template list when `LUA_PATH` is unset: the reference interpreter's
/// current-directory entries (luaconf.h `LUA_PATH_DEFAULT`).
const DEFAULT_PATH: &str = "./?.lua;./?/init.lua";
/// The libraries `package.loaded` holds from the start, as the reference interpreter opens them.
const OPEN_LIBRARIES: &[&str] = &[
    "_G",
    "coroutine",
    "table",
    "io",
    "os",
    "string",
    "math",
    "utf8",
];
/// `package.config`: directory separator, path separator, name mark, executable-dir mark, ignore mark.
const CONFIG: &str = "/\n;\n?\n!\n-\n";

pub(crate) fn install_package(
    cx: &mut NativeContext<'_>,
    globals: RootId,
) -> Result<(), RootedError> {
    let package = cx.create_bare_object();
    let loaded = cx.create_bare_object();
    for &name in OPEN_LIBRARIES {
        let key = cx.string_rooted(name);
        let library = cx.raw_get(globals, key);
        cx.raw_set(loaded, key, library)?;
    }
    let default_path = initial_package_path(cx);
    let path = std::env::var("LUA_PATH").map_or_else(
        |_| default_path.clone(),
        |p| p.replace(";;", &format!(";{default_path};")),
    );
    let fields = [
        ("loaded", loaded),
        ("preload", cx.create_bare_object()),
        ("path", cx.string_rooted(&path)),
        ("config", cx.string_rooted(CONFIG)),
    ];
    for (name, value) in fields {
        let key = cx.string_rooted(name);
        cx.raw_set(package, key, value)?;
    }
    let loaded_key = cx.string_rooted("package");
    cx.raw_set(loaded, loaded_key, package)?;
    cx.raw_set(globals, loaded_key, package)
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

fn is_nil(cx: &NativeContext<'_>, value: RootId) -> bool {
    matches!(
        cx.value_type_rooted(value),
        None | Some(ValueType::Undefined | ValueType::Null)
    )
}

fn field(cx: &mut NativeContext<'_>, table: RootId, name: &str) -> RootId {
    let key = cx.string_rooted(name);
    cx.raw_get(table, key)
}

/// The first `package.path` template, with `?` replaced by `name` (dots as directory separators),
/// naming a readable file; else the "no file" lines of the not-found message.
fn search_path(name: &str, path: &str) -> Result<String, String> {
    let stem = name.replace('.', "/");
    let mut tried = String::new();
    for template in path.split(';').filter(|t| !t.is_empty()) {
        let candidate = template.replace('?', &stem);
        if std::fs::File::open(&candidate).is_ok() {
            return Ok(candidate);
        }
        tried.push_str(&format!("\n\tno file '{candidate}'"));
    }
    Err(tried)
}

fn load_module_file(
    cx: &mut NativeContext<'_>,
    name: &str,
    file: &str,
) -> Result<(RootId, RootId), RootedError> {
    let file_root = alloc_lua_bytes(cx, file.as_bytes());
    let undef = cx.undefined();
    let chunk = host_loadfile(cx, undef, &[file_root])?;
    let failure = cx.take_extra_returns();
    if is_nil(cx, chunk) {
        let reason = failure
            .first()
            .and_then(|&m| extract_lua_bytes(cx, m).ok().flatten())
            .unwrap_or_default();
        return Err(raise_msg(
            cx,
            &format!(
                "error loading module '{name}' from file '{file}':\n\t{}",
                String::from_utf8_lossy(&reason)
            ),
        ));
    }
    Ok((chunk, file_root))
}

/// The loader for `name` and its extra argument: a `package.preload` entry, else a chunk loaded
/// from the file `package.path` finds.
fn find_loader(
    cx: &mut NativeContext<'_>,
    package: RootId,
    name: &str,
) -> Result<(RootId, RootId), RootedError> {
    let preload = field(cx, package, "preload");
    let key = cx.string_rooted(name);
    let preloaded = cx.raw_get(preload, key);
    if !is_nil(cx, preloaded) {
        return Ok((preloaded, cx.string_rooted(":preload:")));
    }
    let path_value = field(cx, package, "path");
    let path = extract_lua_bytes(cx, path_value)?
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default();
    let file = search_path(name, &path).map_err(|tried| {
        raise_msg(
            cx,
            &format!("module '{name}' not found:\n\tno field package.preload['{name}']{tried}"),
        )
    })?;
    load_module_file(cx, name, &file)
}

pub(crate) fn host_require(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let name_root = check_arg(args, cx, "require", 1)?;
    let Some(name_bytes) = extract_lua_bytes(cx, name_root)? else {
        return Err(bad_arg(cx, "require", 1, "string expected"));
    };
    let name = String::from_utf8_lossy(&name_bytes).into_owned();
    let globals = cx.global_object();
    let package = field(cx, globals, "package");
    let loaded = field(cx, package, "loaded");
    let cached = cx.raw_get(loaded, name_root);
    if !is_nil(cx, cached) && cx.truthy_rooted(cached)? {
        return Ok(cached);
    }
    let (loader, extra) = find_loader(cx, package, &name)?;
    let undef = cx.undefined();
    let result = cx.call_rooted(loader, undef, &[name_root, extra])?;
    cx.take_extra_returns();
    if !is_nil(cx, result) {
        cx.raw_set(loaded, name_root, result)?;
    }
    let mut module = cx.raw_get(loaded, name_root);
    if is_nil(cx, module) {
        module = cx.boolean(true);
        cx.raw_set(loaded, name_root, module)?;
    }
    cx.return_multiple(&[module, extra])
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
