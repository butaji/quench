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
pub(super) const MIN_ID: HostFunctionId = operation("math_min");
pub(super) const MAX_ID: HostFunctionId = operation("math_max");
pub const TONUMBER_ID: HostFunctionId = operation("tonumber");
pub const ERROR_ID: HostFunctionId = operation("error");
pub const PRINT_ID: HostFunctionId = operation("print");
pub const LOAD_ID: HostFunctionId = operation(super::base_load::LOAD_GLOBAL);

/// Each field receives its own callback directly. Only globals and bytecode helpers
/// need global bindings, so library initialization never looks up a private key.
type Members = &'static [(&'static str, HostFunctionId)];

type Initialize = fn(&mut NativeContext<'_>, RootId) -> Result<(), RootedError>;

/// The installer and the initial global environment read the same bindings.
const LIBRARIES: &[(&str, Members, Option<Initialize>)] = &[
    ("math", entries::MATH, Some(super::math::install_math_constants)),
    ("string", entries::STRING, Some(string_prototype)),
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
    let index = cx.string_rooted("__index");
    cx.raw_set(metatable, index, string)?;
    cx.install_host_functions(metatable, entries::STRING_ARITH)?;
    cx.set_string_prototype(metatable);
    Ok(())
}

pub(super) fn install_libraries(
    cx: &mut NativeContext<'_>,
    globals: RootId,
    loaded: RootId,
) -> Result<(), RootedError> {
    for &(name, members, initialize) in LIBRARIES {
        let table = cx.create_bare_object();
        cx.install_host_functions(table, members)?;
        let key = cx.string_rooted(name);
        cx.raw_set(globals, key, table)?;
        cx.raw_set(loaded, key, table)?;
        if let Some(initialize) = initialize {
            initialize(cx, table)?;
        }
    }
    Ok(())
}
