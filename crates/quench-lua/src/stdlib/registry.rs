//! Lua 5.4 host metamethod table and native stdlib function registry.

use super::helpers::raise_msg;
use quench_runtime::{
    HostFunctionId, HostIntrinsic, META_HOOK_COUNT, MetaHook, NativeContext, RootId, RootedError,
};

/// The metatable field each `MetaHook` names, by the hook's index.
pub const METAMETHOD_NAMES: [&str; META_HOOK_COUNT] = [
    "__index",
    "__newindex",
    "__call",
    "__add",
    "__sub",
    "__mul",
    "__div",
    "__idiv",
    "__mod",
    "__pow",
    "__unm",
    "__band",
    "__bor",
    "__bxor",
    "__bnot",
    "__shl",
    "__shr",
    "__concat",
    "__len",
    "__eq",
    "__lt",
    "__le",
];

mod entries;
pub(super) use entries::{BESIDE_OPERATIONS, LUA_HOST_FUNCTIONS};

#[inline(always)]
pub(super) const fn host_intrinsic(index: usize) -> Option<HostIntrinsic> {
    if index < entries::HOST_INTRINSICS.len() {
        entries::HOST_INTRINSICS[index]
    } else {
        None
    }
}

/// The host function the realm binds as global `global`, by its index in `LUA_HOST_FUNCTIONS`.
pub fn global_function(global: &str) -> Option<HostFunctionId> {
    LUA_HOST_FUNCTIONS
        .iter()
        .position(|function| function.global == Some(global))
        .map(|index| HostFunctionId(index as u32))
}

/// The runtime intrinsic of host function `function`: the row the VM runs for its call
/// (`Host::host_function_intrinsic`), which a projection specializes.
pub fn function_intrinsic(function: HostFunctionId) -> Option<HostIntrinsic> {
    host_intrinsic(function.0 as usize)
}

/// Resolve static references to the dispatch table while compiling the host.
const fn operation(name: &str) -> HostFunctionId {
    quench_runtime::host_functions!(@id LUA_HOST_FUNCTIONS, name)
}

pub(crate) const CO_WRAP_CALL_ID: HostFunctionId = operation("co_wrap_call");
pub(crate) const GMATCH_NEXT_ID: HostFunctionId = operation("str_gmatch_next");
pub(super) const APPEND_TAIL_ID: HostFunctionId = operation("__qlua_append_tail");
pub(crate) const RET_TAIL_ID: HostFunctionId = operation("__qlua_ret_tail");
pub(super) const UTF8_NEXT_ID: HostFunctionId = operation("utf8_next");
pub(super) const MIN_ID: HostFunctionId = operation("math_min");
pub(super) const MAX_ID: HostFunctionId = operation("math_max");
pub const TONUMBER_ID: HostFunctionId = operation("tonumber");
pub const ERROR_ID: HostFunctionId = operation("error");
pub const PRINT_ID: HostFunctionId = operation("print");
pub const LOAD_ID: HostFunctionId = operation(super::base_load::LOAD_GLOBAL);
/// The initializer of a lazy library member (`define_lazy_library`).
pub(crate) const LIBRARY_INITIALIZE_ID: HostFunctionId = operation("library_initialize");

/// Each field receives its own callback directly. Only globals and bytecode helpers
/// need global bindings, so library initialization never looks up a private key.
type Members = &'static [(&'static str, HostFunctionId)];

type Initialize = fn(&mut NativeContext<'_>, RootId) -> Result<(), RootedError>;

const STRING_LIBRARY: &str = "string";

/// The installer and the initial global environment read the same bindings. Every library's
/// table is built on the first read of its global or `package.loaded` entry, except `string`:
/// its metatable's `__index` is read when the metatable is set, so its table is built with it.
const LIBRARIES: &[(&str, Members, Option<Initialize>)] = &[
    ("math", entries::MATH, Some(super::math::install_math_constants)),
    (STRING_LIBRARY, entries::STRING, None),
    ("table", entries::TABLE, None),
    ("coroutine", entries::COROUTINE, None),
    ("io", entries::IO, None),
    ("os", entries::OS, None),
    ("utf8", entries::UTF8, None),
];

pub(super) fn global_methods(visit: &mut quench_runtime::staged::host_rows::MethodVisitor<'_>) {
    for &(table, members, _) in LIBRARIES {
        for &(key, id) in members {
            visit(table, key, id);
        }
    }
}

pub(super) fn library_names() -> Vec<&'static str> {
    LIBRARIES.iter().map(|&(name, ..)| name).collect()
}

fn string_prototype(cx: &mut NativeContext<'_>, string: RootId) -> Result<(), RootedError> {
    let metatable = cx.create_bare_object();
    let index = cx.string_rooted(METAMETHOD_NAMES[MetaHook::Index as usize]);
    cx.raw_set(metatable, index, string)?;
    cx.install_host_functions(metatable, entries::STRING_ARITH)?;
    cx.set_string_prototype(metatable);
    Ok(())
}

/// The entry of library `name` in `LIBRARIES`: its members and its initializer.
fn library_entry(name: &str) -> Option<(Members, Option<Initialize>)> {
    LIBRARIES
        .iter()
        .find(|(candidate, ..)| *candidate == name)
        .map(|&(_, members, initialize)| (members, initialize))
}

/// The table of library `name`, built on its first request and cached in `cache`, so that every
/// holder of the library reads the one table.
fn library_table(
    cx: &mut NativeContext<'_>,
    cache: RootId,
    name: &str,
) -> Result<RootId, RootedError> {
    let key = cx.string_rooted(name);
    let cached = cx.raw_get(cache, key);
    if !super::package::is_nil(cx, cached) {
        return Ok(cached);
    }
    let Some((members, initialize)) = library_entry(name) else {
        return Err(raise_msg(cx, &format!("unknown library '{name}'")));
    };
    let table = cx.create_bare_object();
    cx.install_host_functions(table, members)?;
    cx.raw_set(cache, key, table)?;
    if let Some(initialize) = initialize {
        initialize(cx, table)?;
    }
    Ok(table)
}

/// A field of the data a lazy library initializer carries.
#[derive(Clone, Copy)]
enum LazyField {
    Name,
    Holder,
    Cache,
}

impl LazyField {
    const fn key(self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::Holder => "holder",
            Self::Cache => "cache",
        }
    }
}

fn data_field(cx: &mut NativeContext<'_>, data: RootId, field: LazyField) -> RootId {
    let key = cx.string_rooted(field.key());
    cx.raw_get(data, key)
}

/// The initializer of one lazy library member: it materializes the library its data names (or
/// takes the cached table) and defines the table on the data's holder.
pub(super) fn host_library_initialize(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    _args: &[RootId],
) -> Result<RootId, RootedError> {
    let data = cx.host_function_data()?;
    let name_root = data_field(cx, data, LazyField::Name);
    let Some(name) = cx.string_text(name_root)? else {
        return Err(raise_msg(cx, "library initializer without a name"));
    };
    let cache = data_field(cx, data, LazyField::Cache);
    let holder = data_field(cx, data, LazyField::Holder);
    let table = library_table(cx, cache, &name)?;
    cx.raw_set(holder, name_root, table)?;
    Ok(cx.undefined())
}

/// Defines `name` on `holder` as a lazy data property whose initializer builds library `name`
/// through the shared `cache`.
fn define_lazy_library(
    cx: &mut NativeContext<'_>,
    holder: RootId,
    cache: RootId,
    name: &str,
) -> Result<(), RootedError> {
    let data = cx.create_bare_object();
    let name_value = cx.string_rooted(name);
    for (field, value) in [
        (LazyField::Name, name_value),
        (LazyField::Holder, holder),
        (LazyField::Cache, cache),
    ] {
        let key = cx.string_rooted(field.key());
        cx.raw_set(data, key, value)?;
    }
    let initializer = cx.host_function_with_data(LIBRARY_INITIALIZE_ID, data)?;
    cx.define_lazy_data_properties_rooted(holder, &[name], true, initializer)?;
    cx.release_root(initializer);
    Ok(())
}

/// Builds `string` now, with its metatable, and binds it on `globals` and `loaded`.
fn install_string_library(
    cx: &mut NativeContext<'_>,
    globals: RootId,
    loaded: RootId,
    cache: RootId,
) -> Result<(), RootedError> {
    let table = library_table(cx, cache, STRING_LIBRARY)?;
    let key = cx.string_rooted(STRING_LIBRARY);
    cx.raw_set(globals, key, table)?;
    cx.raw_set(loaded, key, table)?;
    string_prototype(cx, table)
}

pub(super) fn install_libraries(
    cx: &mut NativeContext<'_>,
    globals: RootId,
    loaded: RootId,
) -> Result<(), RootedError> {
    let cache = cx.create_bare_object();
    install_string_library(cx, globals, loaded, cache)?;
    for &(name, _, _) in LIBRARIES.iter().filter(|(name, ..)| *name != STRING_LIBRARY) {
        define_lazy_library(cx, globals, cache, name)?;
        define_lazy_library(cx, loaded, cache, name)?;
    }
    Ok(())
}
