//! Lua 5.4 host metamethod table and native stdlib function registry.

use super::helpers as h;
use quench_runtime::{HostFunction, HostFunctionId, HostIntrinsic, META_HOOK_COUNT};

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

macro_rules! hf {
    ($n:expr, $l:expr, $g:expr, $f:path) => {
        HostFunction { name: $n, length: $l, global: $g, call: $f }
    };
}

#[path = "registry/entries_core.rs"]
mod entries_core;
#[path = "registry/entries_lib.rs"]
mod entries_lib;

const fn clone_host_function(entry: &HostFunction) -> HostFunction {
    HostFunction {
        name: entry.name,
        length: entry.length,
        global: entry.global,
        call: entry.call,
    }
}

const TOTAL_HOST_FUNCTIONS: usize =
    entries_core::CORE_HOST_FUNCTIONS.len() + entries_lib::LIB_HOST_FUNCTIONS.len();

const fn build_lua_host_functions() -> [HostFunction; TOTAL_HOST_FUNCTIONS] {
    let mut out = [const {
        HostFunction { name: "", length: 0, global: None, call: h::host_ret }
    }; TOTAL_HOST_FUNCTIONS];
    let mut i = 0;
    while i < entries_core::CORE_HOST_FUNCTIONS.len() {
        out[i] = clone_host_function(&entries_core::CORE_HOST_FUNCTIONS[i]);
        i += 1;
    }
    let base = entries_core::CORE_HOST_FUNCTIONS.len();
    let mut j = 0;
    while j < entries_lib::LIB_HOST_FUNCTIONS.len() {
        out[base + j] = clone_host_function(&entries_lib::LIB_HOST_FUNCTIONS[j]);
        j += 1;
    }
    out
}

const LUA_HOST_FUNCTIONS_STORAGE: [HostFunction; TOTAL_HOST_FUNCTIONS] =
    build_lua_host_functions();

pub(super) const LUA_HOST_FUNCTIONS: &[HostFunction] = &LUA_HOST_FUNCTIONS_STORAGE;

/// Prefix identifying coroutine host functions that inspect or manipulate activations.
const COROUTINE_HOST_PREFIX: &[u8] = b"co_";

const fn starts_with_bytes(haystack: &[u8], prefix: &[u8]) -> bool {
    if haystack.len() < prefix.len() {
        return false;
    }
    let mut i = 0;
    while i < prefix.len() {
        if haystack[i] != prefix[i] {
            return false;
        }
        i += 1;
    }
    true
}

const fn bytes_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

const INTRINSIC_NAMES: &[(&[u8], HostIntrinsic)] = &[
    (b"__qlua_ret", HostIntrinsic::ReturnMulti),
    (b"assert", HostIntrinsic::ReturnMultiIfFirstHolds),
    (b"__qlua_take_extra", HostIntrinsic::TakeExtraReturns),
    (b"__qlua_take_extra1", HostIntrinsic::TakeFirstExtraReturn),
    (b"__qlua_pack_tail", HostIntrinsic::PackTrailingReturns),
    (b"next", HostIntrinsic::RawNext),
    (b"math_abs", HostIntrinsic::ExactAbs),
    (b"math_ceil", HostIntrinsic::ExactCeil),
    (b"math_floor", HostIntrinsic::ExactFloor),
    (b"math_sqrt", HostIntrinsic::FloatSqrt),
    (b"tbl_insert", HostIntrinsic::SequenceAppendOneBased),
    (b"tbl_concat", HostIntrinsic::SequenceConcatOneBased),
    (b"str_sub", HostIntrinsic::StringSliceOneBased),
    (b"setmetatable", HostIntrinsic::SetMetaDescriptor),
];

const fn intrinsic_for_name(name: &[u8]) -> Option<HostIntrinsic> {
    let mut i = 0;
    while i < INTRINSIC_NAMES.len() {
        if bytes_eq(name, INTRINSIC_NAMES[i].0) {
            return Some(INTRINSIC_NAMES[i].1);
        }
        i += 1;
    }
    None
}

/// Compile-time mapping of `LUA_HOST_FUNCTIONS` indices onto runtime `HostIntrinsic` variants.
const HOST_INTRINSICS: [Option<HostIntrinsic>; LUA_HOST_FUNCTIONS.len()] = {
    let mut table = [None; LUA_HOST_FUNCTIONS.len()];
    let mut i = 0;
    while i < LUA_HOST_FUNCTIONS.len() {
        table[i] = intrinsic_for_name(LUA_HOST_FUNCTIONS[i].name.as_bytes());
        i += 1;
    }
    table
};

#[inline(always)]
pub(super) const fn host_intrinsic(index: usize) -> Option<HostIntrinsic> {
    if index < HOST_INTRINSICS.len() {
        HOST_INTRINSICS[index]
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

/// Compile-time bitset of `LUA_HOST_FUNCTIONS` entries safe to run beside frameless lane activations.
const HOST_BESIDE_MASK: u128 = {
    let mut mask = 0_u128;
    let mut i = 0;
    while i < LUA_HOST_FUNCTIONS.len() {
        if !starts_with_bytes(LUA_HOST_FUNCTIONS[i].name.as_bytes(), COROUTINE_HOST_PREFIX) {
            mask |= 1_u128 << i;
        }
        i += 1;
    }
    mask
};

const _: () = assert!(LUA_HOST_FUNCTIONS.len() <= u128::BITS as usize);

#[inline(always)]
pub(super) const fn runs_beside_activations(index: usize) -> bool {
    index < LUA_HOST_FUNCTIONS.len() && ((HOST_BESIDE_MASK >> index) & 1) != 0
}

/// Indices in `LUA_HOST_FUNCTIONS` used directly for stateful native closures.
pub(crate) const CO_WRAP_CALL_ID: HostFunctionId = HostFunctionId(56);
pub(crate) const GMATCH_NEXT_ID: HostFunctionId = HostFunctionId(57);

/// `tonumber`, whose answer for a value of a static subtype a projection derives (`base::host_tonumber`).
pub const TONUMBER_ID: HostFunctionId = HostFunctionId(12);

const _: () = assert!(bytes_eq(
    LUA_HOST_FUNCTIONS[TONUMBER_ID.0 as usize].name.as_bytes(),
    b"tonumber"
));
/// `error`, whose raise of a text a projection builds as an error record (`base::host_error`).
pub(crate) const RET_TAIL_ID: HostFunctionId = HostFunctionId(1);
const _: () = assert!(bytes_eq(
    LUA_HOST_FUNCTIONS[RET_TAIL_ID.0 as usize].name.as_bytes(),
    b"__qlua_ret_tail"
));

pub const ERROR_ID: HostFunctionId = HostFunctionId(15);

const _: () = assert!(bytes_eq(LUA_HOST_FUNCTIONS[ERROR_ID.0 as usize].name.as_bytes(), b"error"));
/// `print`, whose line of one value a projection writes as `console.log` does (`base::host_print`).
pub const PRINT_ID: HostFunctionId = HostFunctionId(10);

const _: () = assert!(bytes_eq(
    LUA_HOST_FUNCTIONS[PRINT_ID.0 as usize].name.as_bytes(),
    b"print"
));
/// `load`, whose call of a literal text a projection answers with the chunk compiled ahead of it
/// (`compiler::literal_chunk`).
pub const LOAD_ID: HostFunctionId = HostFunctionId(26);

const _: () = assert!(bytes_eq(
    LUA_HOST_FUNCTIONS[LOAD_ID.0 as usize].name.as_bytes(),
    super::base_load::LOAD_GLOBAL.as_bytes()
));
const _: () = assert!(bytes_eq(
    LUA_HOST_FUNCTIONS[CO_WRAP_CALL_ID.0 as usize].name.as_bytes(),
    b"co_wrap_call"
));
const _: () = assert!(bytes_eq(
    LUA_HOST_FUNCTIONS[GMATCH_NEXT_ID.0 as usize].name.as_bytes(),
    b"str_gmatch_next"
));

