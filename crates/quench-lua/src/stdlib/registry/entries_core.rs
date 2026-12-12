//! Core VM helper, base, math, and coroutine host function entries (indices 0..58).

use super::super::{
    base as b, base_load as bl, coroutine as co, helpers as h, helpers_num as hn, math as m,
    string_pattern as sp,
};
use quench_runtime::HostFunction;

pub(super) const CORE_HOST_FUNCTIONS: &[HostFunction] = &[
    hf!("__qlua_ret", 0, Some("\0host:qlua_ret"), h::host_ret),
    hf!(
        "__qlua_ret_tail",
        0,
        Some("\0host:qlua_ret_tail"),
        h::host_ret_tail
    ),
    hf!(
        "__qlua_ret_spread",
        0,
        Some("\0host:qlua_ret_spread"),
        h::host_ret_spread
    ),
    hf!(
        "__qlua_take_extra",
        0,
        Some("\0host:qlua_take_extra"),
        h::host_take_extra
    ),
    hf!(
        "__qlua_pack_tail",
        0,
        Some("\0host:qlua_pack_tail"),
        h::host_pack_tail
    ),
    hf!(
        "__qlua_pack_spread",
        0,
        Some("\0host:qlua_pack_spread"),
        h::host_pack_spread
    ),
    hf!(
        "__qlua_append_tail",
        0,
        Some("\0host:qlua_append_tail"),
        h::host_append_tail
    ),
    hf!(
        "__qlua_append_spread",
        0,
        Some("\0host:qlua_append_spread"),
        h::host_append_spread
    ),
    hf!(
        "__qlua_for_prep",
        3,
        Some("\0host:qlua_for_prep"),
        hn::host_for_prep
    ),
    hf!(
        "__qlua_close_var",
        2,
        Some("\0host:qlua_close_var"),
        h::host_close_var
    ),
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
    hf!(
        "setmetatable",
        2,
        Some("setmetatable"),
        b::host_setmetatable
    ),
    hf!(
        "getmetatable",
        1,
        Some("getmetatable"),
        b::host_getmetatable
    ),
    hf!("next", 1, Some("next"), b::host_next),
    hf!("pairs", 1, Some("pairs"), b::host_pairs),
    hf!("ipairs", 1, Some("ipairs"), b::host_ipairs),
    hf!("select", 1, Some("select"), bl::host_select),
    hf!("load", 1, Some("load"), bl::host_load),
    hf!("loadfile", 1, Some("loadfile"), bl::host_loadfile),
    hf!("dofile", 1, Some("dofile"), bl::host_dofile),
    hf!(
        "math_abs",
        1,
        Some("\0host:qlua_math_abs"),
        m::host_math_abs
    ),
    hf!(
        "math_acos",
        1,
        Some("\0host:qlua_math_acos"),
        m::host_math_acos
    ),
    hf!(
        "math_asin",
        1,
        Some("\0host:qlua_math_asin"),
        m::host_math_asin
    ),
    hf!(
        "math_atan",
        1,
        Some("\0host:qlua_math_atan"),
        m::host_math_atan
    ),
    hf!(
        "math_ceil",
        1,
        Some("\0host:qlua_math_ceil"),
        m::host_math_ceil
    ),
    hf!(
        "math_cos",
        1,
        Some("\0host:qlua_math_cos"),
        m::host_math_cos
    ),
    hf!(
        "math_deg",
        1,
        Some("\0host:qlua_math_deg"),
        m::host_math_deg
    ),
    hf!(
        "math_exp",
        1,
        Some("\0host:qlua_math_exp"),
        m::host_math_exp
    ),
    hf!(
        "math_floor",
        1,
        Some("\0host:qlua_math_floor"),
        m::host_math_floor
    ),
    hf!(
        "math_fmod",
        2,
        Some("\0host:qlua_math_fmod"),
        m::host_math_fmod
    ),
    hf!(
        "math_log",
        1,
        Some("\0host:qlua_math_log"),
        m::host_math_log
    ),
    hf!(
        "math_max",
        1,
        Some("\0host:qlua_math_max"),
        m::host_math_max
    ),
    hf!(
        "math_min",
        1,
        Some("\0host:qlua_math_min"),
        m::host_math_min
    ),
    hf!(
        "math_modf",
        1,
        Some("\0host:qlua_math_modf"),
        m::host_math_modf
    ),
    hf!(
        "math_rad",
        1,
        Some("\0host:qlua_math_rad"),
        m::host_math_rad
    ),
    hf!(
        "math_random",
        0,
        Some("\0host:qlua_math_random"),
        m::host_math_random
    ),
    hf!(
        "math_randomseed",
        0,
        Some("\0host:qlua_math_randomseed"),
        m::host_math_randomseed
    ),
    hf!(
        "math_sin",
        1,
        Some("\0host:qlua_math_sin"),
        m::host_math_sin
    ),
    hf!(
        "math_sqrt",
        1,
        Some("\0host:qlua_math_sqrt"),
        m::host_math_sqrt
    ),
    hf!(
        "math_tan",
        1,
        Some("\0host:qlua_math_tan"),
        m::host_math_tan
    ),
    hf!(
        "math_tointeger",
        1,
        Some("\0host:qlua_math_tointeger"),
        m::host_math_tointeger
    ),
    hf!(
        "math_type",
        1,
        Some("\0host:qlua_math_type"),
        m::host_math_type
    ),
    hf!(
        "math_ult",
        2,
        Some("\0host:qlua_math_ult"),
        m::host_math_ult
    ),
    hf!(
        "co_create",
        1,
        Some("\0host:qlua_co_create"),
        co::host_co_create
    ),
    hf!(
        "co_resume",
        1,
        Some("\0host:qlua_co_resume"),
        co::host_co_resume
    ),
    hf!(
        "co_yield",
        0,
        Some("\0host:qlua_co_yield"),
        co::host_co_yield
    ),
    hf!(
        "co_status",
        1,
        Some("\0host:qlua_co_status"),
        co::host_co_status
    ),
    hf!("co_wrap_call", 0, None, co::host_co_wrap_call),
    hf!("str_gmatch_next", 0, None, sp::host_str_gmatch_next),
];
