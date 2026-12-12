//! Lua 5.4 `package` library: `require` over `package.loaded`, `package.preload` and the
//! `package.path` file searcher (lua 5.4 manual §6.3).

use super::base_load::host_loadfile;
use super::helpers::{alloc_lua_bytes, bad_arg, check_arg, extract_lua_bytes, raise_msg};
use quench_runtime::{NativeContext, RootId, RootedError, ValueType};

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
    let path = std::env::var("LUA_PATH").map_or_else(
        |_| DEFAULT_PATH.to_owned(),
        |p| p.replace(";;", &format!(";{DEFAULT_PATH};")),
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

/// The chunk of the module `name` found at `file`, with the file name as its loader data.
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
    if !is_nil(cx, cached) {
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
