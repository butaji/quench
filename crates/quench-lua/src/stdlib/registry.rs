//! Lua 5.4 host metamethod table and native stdlib function registry.

use quench_runtime::{
    HostFunctionId, HostIntrinsic, META_HOOK_COUNT, NativeContext, RootId, RootedError,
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
pub(crate) const RET_TAIL_ID: HostFunctionId = operation("__qlua_ret_tail");
pub(super) const UTF8_NEXT_ID: HostFunctionId = operation("utf8_next");
pub const TONUMBER_ID: HostFunctionId = operation("tonumber");
pub const ERROR_ID: HostFunctionId = operation("error");
pub const PRINT_ID: HostFunctionId = operation("print");
pub const LOAD_ID: HostFunctionId = operation(super::base_load::LOAD_GLOBAL);

/// Each field receives its own callback directly. Only globals and bytecode helpers
/// need global bindings, so library initialization never looks up a private key.
type Members = &'static [(&'static str, HostFunctionId)];

fn library(
    cx: &mut NativeContext<'_>,
    globals: RootId,
    loaded: RootId,
    name: &str,
    members: Members,
) -> Result<RootId, RootedError> {
    let table = cx.create_bare_object();
    cx.install_host_functions(table, members)?;
    let key = cx.string_rooted(name);
    cx.raw_set(globals, key, table)?;
    cx.raw_set(loaded, key, table)?;
    Ok(table)
}

pub(super) fn install_libraries(
    cx: &mut NativeContext<'_>,
    globals: RootId,
    loaded: RootId,
) -> Result<(), RootedError> {
    let math = library(cx, globals, loaded, "math", entries::MATH)?;
    super::math::install_math_constants(cx, math)?;
    let string = library(cx, globals, loaded, "string", entries::STRING)?;
    let metatable = cx.create_bare_object();
    let index = cx.string_rooted("__index");
    cx.raw_set(metatable, index, string)?;
    cx.install_host_functions(metatable, entries::STRING_ARITH)?;
    cx.set_string_prototype(metatable);
    for (name, members) in [
        ("table", entries::TABLE),
        ("coroutine", entries::COROUTINE),
        ("io", entries::IO),
        ("os", entries::OS),
        ("utf8", entries::UTF8),
    ] {
        library(cx, globals, loaded, name, members)?;
    }
    Ok(())
}
