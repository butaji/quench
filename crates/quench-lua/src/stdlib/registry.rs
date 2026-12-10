//! Lua 5.4 host metamethod table and native stdlib function registry.

use super::{
    base as b, base_load as bl, coroutine as co, helpers as h, helpers_num as hn, math as m,
    os_io_utf8 as o, string as s, string_arith as sa, string_format as sf, string_pattern as sp,
    table_co as tc,
};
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

macro_rules! hf {
    ($n:expr, $l:expr, $g:expr, $f:path) => {
        HostFunction { name: $n, length: $l, global: $g, call: $f }
    };
}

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
    (b"__qlua_take_extra", HostIntrinsic::TakeExtraReturns),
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

/// Indices in `LUA_HOST_FUNCTIONS` used directly for stateful native closures.
pub(crate) const CO_WRAP_CALL_ID: HostFunctionId = HostFunctionId(56);
pub(crate) const GMATCH_NEXT_ID: HostFunctionId = HostFunctionId(57);

#[rustfmt::skip]
pub(super) const LUA_HOST_FUNCTIONS: &[HostFunction] = &[
    hf!("__qlua_ret", 0, Some("\0host:qlua_ret"), h::host_ret),
    hf!("__qlua_ret_tail", 0, Some("\0host:qlua_ret_tail"), h::host_ret_tail),
    hf!("__qlua_ret_spread", 0, Some("\0host:qlua_ret_spread"), h::host_ret_spread),
    hf!("__qlua_take_extra", 0, Some("\0host:qlua_take_extra"), h::host_take_extra),
    hf!("__qlua_pack_tail", 0, Some("\0host:qlua_pack_tail"), h::host_pack_tail),
    hf!("__qlua_pack_spread", 0, Some("\0host:qlua_pack_spread"), h::host_pack_spread),
    hf!("__qlua_append_tail", 0, Some("\0host:qlua_append_tail"), h::host_append_tail),
    hf!("__qlua_append_spread", 0, Some("\0host:qlua_append_spread"), h::host_append_spread),
    hf!("__qlua_for_prep", 3, Some("\0host:qlua_for_prep"), hn::host_for_prep),
    hf!("__qlua_close_var", 2, Some("\0host:qlua_close_var"), h::host_close_var),
    hf!("print", 0, Some("print"), b::host_print),
    hf!("tostring", 1, Some("tostring"), b::host_tostring),
    hf!("tonumber", 1, Some("tonumber"), b::host_tonumber),
    hf!("type", 1, Some("type"), b::host_type),
    hf!("assert", 1, Some("assert"), b::host_assert),
    hf!("error", 1, Some("error"), b::host_error),
    hf!("rawget", 2, Some("rawget"), b::host_rawget),
    hf!("rawset", 3, Some("rawset"), b::host_rawset),
    hf!("rawequal", 2, Some("rawequal"), b::host_rawequal),
    hf!("rawlen", 1, Some("rawlen"), b::host_rawlen),
    hf!("setmetatable", 2, Some("setmetatable"), b::host_setmetatable),
    hf!("getmetatable", 1, Some("getmetatable"), b::host_getmetatable),
    hf!("next", 1, Some("next"), b::host_next),
    hf!("pairs", 1, Some("pairs"), b::host_pairs),
    hf!("ipairs", 1, Some("ipairs"), b::host_ipairs),
    hf!("select", 1, Some("select"), bl::host_select),
    hf!("load", 1, Some("load"), bl::host_load),
    hf!("loadfile", 1, Some("loadfile"), bl::host_loadfile),
    hf!("dofile", 1, Some("dofile"), bl::host_dofile),
    hf!("math_abs", 1, Some("\0host:qlua_math_abs"), m::host_math_abs),
    hf!("math_acos", 1, Some("\0host:qlua_math_acos"), m::host_math_acos),
    hf!("math_asin", 1, Some("\0host:qlua_math_asin"), m::host_math_asin),
    hf!("math_atan", 1, Some("\0host:qlua_math_atan"), m::host_math_atan),
    hf!("math_ceil", 1, Some("\0host:qlua_math_ceil"), m::host_math_ceil),
    hf!("math_cos", 1, Some("\0host:qlua_math_cos"), m::host_math_cos),
    hf!("math_deg", 1, Some("\0host:qlua_math_deg"), m::host_math_deg),
    hf!("math_exp", 1, Some("\0host:qlua_math_exp"), m::host_math_exp),
    hf!("math_floor", 1, Some("\0host:qlua_math_floor"), m::host_math_floor),
    hf!("math_fmod", 2, Some("\0host:qlua_math_fmod"), m::host_math_fmod),
    hf!("math_log", 1, Some("\0host:qlua_math_log"), m::host_math_log),
    hf!("math_max", 1, Some("\0host:qlua_math_max"), m::host_math_max),
    hf!("math_min", 1, Some("\0host:qlua_math_min"), m::host_math_min),
    hf!("math_modf", 1, Some("\0host:qlua_math_modf"), m::host_math_modf),
    hf!("math_rad", 1, Some("\0host:qlua_math_rad"), m::host_math_rad),
    hf!("math_random", 0, Some("\0host:qlua_math_random"), m::host_math_random),
    hf!("math_randomseed", 0, Some("\0host:qlua_math_randomseed"), m::host_math_randomseed),
    hf!("math_sin", 1, Some("\0host:qlua_math_sin"), m::host_math_sin),
    hf!("math_sqrt", 1, Some("\0host:qlua_math_sqrt"), m::host_math_sqrt),
    hf!("math_tan", 1, Some("\0host:qlua_math_tan"), m::host_math_tan),
    hf!("math_tointeger", 1, Some("\0host:qlua_math_tointeger"), m::host_math_tointeger),
    hf!("math_type", 1, Some("\0host:qlua_math_type"), m::host_math_type),
    hf!("math_ult", 2, Some("\0host:qlua_math_ult"), m::host_math_ult),
    hf!("co_create", 1, Some("\0host:qlua_co_create"), co::host_co_create),
    hf!("co_resume", 1, Some("\0host:qlua_co_resume"), co::host_co_resume),
    hf!("co_yield", 0, Some("\0host:qlua_co_yield"), co::host_co_yield),
    hf!("co_status", 1, Some("\0host:qlua_co_status"), co::host_co_status),
    hf!("co_wrap_call", 0, None, co::host_co_wrap_call),
    hf!("str_gmatch_next", 0, None, sp::host_str_gmatch_next),
    hf!("co_running", 0, Some("\0host:qlua_co_running"), co::host_co_running),
    hf!("co_isyieldable", 0, Some("\0host:qlua_co_isyieldable"), co::host_co_isyieldable),
    hf!("co_wrap", 1, Some("\0host:qlua_co_wrap"), co::host_co_wrap),
    hf!("tbl_insert", 2, Some("\0host:qlua_tbl_insert"), tc::host_tbl_insert),
    hf!("tbl_remove", 1, Some("\0host:qlua_tbl_remove"), tc::host_tbl_remove),
    hf!("tbl_concat", 1, Some("\0host:qlua_tbl_concat"), tc::host_tbl_concat),
    hf!("tbl_sort", 1, Some("\0host:qlua_tbl_sort"), tc::host_tbl_sort),
    hf!("tbl_pack", 0, Some("\0host:qlua_tbl_pack"), tc::host_tbl_pack),
    hf!("tbl_unpack", 1, Some("\0host:qlua_tbl_unpack"), tc::host_tbl_unpack),
    hf!("tbl_move", 4, Some("\0host:qlua_tbl_move"), tc::host_tbl_move),
    hf!("str_byte", 1, Some("\0host:qlua_str_byte"), s::host_str_byte),
    hf!("str_char", 0, Some("\0host:qlua_str_char"), s::host_str_char),
    hf!("str_len", 1, Some("\0host:qlua_str_len"), s::host_str_len),
    hf!("str_sub", 2, Some("\0host:qlua_str_sub"), s::host_str_sub),
    hf!("str_rep", 2, Some("\0host:qlua_str_rep"), s::host_str_rep),
    hf!("str_reverse", 1, Some("\0host:qlua_str_reverse"), s::host_str_reverse),
    hf!("str_lower", 1, Some("\0host:qlua_str_lower"), s::host_str_lower),
    hf!("str_upper", 1, Some("\0host:qlua_str_upper"), s::host_str_upper),
    hf!("str_format", 1, Some("\0host:qlua_str_format"), sf::host_str_format),
    hf!("str_find", 2, Some("\0host:qlua_str_find"), sp::host_str_find),
    hf!("str_match", 2, Some("\0host:qlua_str_match"), sp::host_str_match),
    hf!("str_gmatch", 2, Some("\0host:qlua_str_gmatch"), sp::host_str_gmatch),
    hf!("str_gsub", 3, Some("\0host:qlua_str_gsub"), sp::host_str_gsub),
    hf!("io_write", 0, Some("\0host:qlua_io_write"), o::host_io_write),
    hf!("io_flush", 0, Some("\0host:qlua_io_flush"), o::host_io_flush),
    hf!("io_read", 0, Some("\0host:qlua_io_read"), o::host_io_read),
    hf!("os_clock", 0, Some("\0host:qlua_os_clock"), o::host_os_clock),
    hf!("os_time", 0, Some("\0host:qlua_os_time"), o::host_os_time),
    hf!("os_getenv", 1, Some("\0host:qlua_os_getenv"), o::host_os_getenv),
    hf!("os_exit", 0, Some("\0host:qlua_os_exit"), o::host_os_exit),
    hf!("utf8_char", 0, Some("\0host:qlua_utf8_char"), o::host_utf8_char),
    hf!("utf8_len", 1, Some("\0host:qlua_utf8_len"), o::host_utf8_len),
    hf!("utf8_codepoint", 1, Some("\0host:qlua_utf8_codepoint"), o::host_utf8_codepoint),
    hf!("utf8_codes", 1, Some("\0host:qlua_utf8_codes"), o::host_utf8_codes),
    hf!("utf8_next", 2, Some("\0host:qlua_utf8_next"), o::host_utf8_next),
    hf!("str_add", 2, Some("\0host:qlua_str_mm_add"), sa::host_str_add),
    hf!("str_sub_mm", 2, Some("\0host:qlua_str_mm_sub"), sa::host_str_sub),
    hf!("str_mul", 2, Some("\0host:qlua_str_mm_mul"), sa::host_str_mul),
    hf!("str_div", 2, Some("\0host:qlua_str_mm_div"), sa::host_str_div),
    hf!("str_idiv", 2, Some("\0host:qlua_str_mm_idiv"), sa::host_str_idiv),
    hf!("str_mod", 2, Some("\0host:qlua_str_mm_mod"), sa::host_str_mod),
    hf!("str_pow", 2, Some("\0host:qlua_str_mm_pow"), sa::host_str_pow),
    hf!("str_unm", 1, Some("\0host:qlua_str_mm_unm"), sa::host_str_unm),
];
