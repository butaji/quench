//! Lua 5.4 host metamethod table and native stdlib function registry.

use super::helpers as h;
use quench_runtime::{HostFunction, HostFunctionId, HostIntrinsic, META_HOOK_COUNT};

pub(super) const METAMETHOD_NAMES: [&str; META_HOOK_COUNT] = [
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

/// The one home of each library's registry prefix: an entry named `<prefix><member>` is the
/// library's `member` (`LIBRARIES`); the string hooks' members are the string metatable's `__<member>`.
macro_rules! lib_prefix {
    (math) => { "math_" };
    (string) => { "str_" };
    (table) => { "tbl_" };
    (coroutine) => { "co_" };
    (io) => { "io_" };
    (os) => { "os_" };
    (utf8) => { "utf8_" };
    (string_hooks) => { "strmm_" };
}

/// The hidden global through which every registry function but a closure is reached.
macro_rules! hidden_global {
    ($($part:expr),+) => { concat!("\0host:qlua_", $($part),+) };
}

/// A library member: `lib!(math, "abs", ..)` is `math.abs`.
macro_rules! lib {
    ($lib:ident, $member:literal, $l:expr, $f:path) => {
        HostFunction {
            name: concat!(lib_prefix!($lib), $member),
            length: $l,
            global: Some(hidden_global!(lib_prefix!($lib), $member)),
            call: $f,
        }
    };
}

/// A global function, reached by its own name.
macro_rules! global {
    ($n:literal, $l:expr, $f:path) => {
        HostFunction { name: $n, length: $l, global: Some($n), call: $f }
    };
}

/// A helper the compiled chunk calls (`INTERNAL_HELPER_PREFIX`).
macro_rules! internal {
    ($n:literal, $l:expr, $f:path) => {
        HostFunction { name: concat!("__qlua_", $n), length: $l, global: Some(hidden_global!($n)), call: $f }
    };
}

/// A function reached only as a native closure over its data (`host_function_with_data`).
macro_rules! closure {
    ($n:literal, $l:expr, $f:path) => {
        HostFunction { name: $n, length: $l, global: None, call: $f }
    };
}

/// A Lua library table: its global name and the registry prefix of its members.
pub(super) struct Library {
    pub(super) name: &'static str,
    pub(super) prefix: &'static str,
}

macro_rules! library {
    ($($lib:ident),+) => { [$(Library { name: stringify!($lib), prefix: lib_prefix!($lib) }),+] };
}

/// The library tables, in the order they become globals.
pub(super) const LIBRARIES: [Library; 7] = library!(math, string, table, coroutine, io, os, utf8);

/// The registry prefix of the string metatable's arithmetic hooks.
pub(super) const STRING_HOOKS_PREFIX: &str = lib_prefix!(string_hooks);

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
const COROUTINE_HOST_PREFIX: &[u8] = lib_prefix!(coroutine).as_bytes();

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
    (b"__qlua_take_extra", HostIntrinsic::TakeExtraReturns),
    (b"__qlua_take_extra1", HostIntrinsic::TakeFirstExtraReturn),
    (b"next", HostIntrinsic::RawNext),
    (b"math_abs", HostIntrinsic::ExactAbs),
    (b"math_ceil", HostIntrinsic::ExactCeil),
    (b"math_floor", HostIntrinsic::ExactFloor),
    (b"math_sqrt", HostIntrinsic::FloatSqrt),
    (b"tbl_insert", HostIntrinsic::SequenceAppendOneBased),
    (b"tbl_concat", HostIntrinsic::SequenceConcatOneBased),
    (b"str_sub", HostIntrinsic::StringSliceOneBased),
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

/// The index of the registry function named `name`; a name the registry lacks fails the build.
const fn host_id(name: &[u8]) -> HostFunctionId {
    let mut i = 0;
    while i < LUA_HOST_FUNCTIONS.len() {
        if bytes_eq(LUA_HOST_FUNCTIONS[i].name.as_bytes(), name) {
            return HostFunctionId(i as u32);
        }
        i += 1;
    }
    panic!("no such Lua host function")
}

/// Indices in `LUA_HOST_FUNCTIONS` used directly for stateful native closures.
pub(crate) const CO_WRAP_CALL_ID: HostFunctionId = host_id(b"co_wrap_call");
pub(crate) const GMATCH_NEXT_ID: HostFunctionId = host_id(b"str_gmatch_next");
