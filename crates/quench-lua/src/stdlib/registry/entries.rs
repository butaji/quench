//! The host dispatch order and the library fields that expose each callback.

use crate::compiler::Helper;
use super::super::{
    base as b, base_load as bl, coroutine as co, helpers as h, math as m,
    os_io_utf8 as o, package as pk, string as s, string_arith as sa,
    table_co as tc,
};
use quench_runtime::string_patterns::{string_format as sf, string_pattern as sp};
use quench_runtime::{NativeContext, RootId, RootedError};

fn host_str_gmatch(cx: &mut NativeContext<'_>, this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    sp::host_str_gmatch(cx, this, args, super::GMATCH_NEXT_ID)
}

fn host_str_format(cx: &mut NativeContext<'_>, this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    sf::host_str_format(cx, this, args, &b::NUMBER_PARSER)
}

// `leaf` (beside, and also `Host::host_function_runs_no_guest_code`): a single-result operation that calls no
// metamethod or other guest code, reads no frame or realm and changes nothing before it can raise.
quench_runtime::host_functions! {
    @catalog pub(in crate::stdlib) LUA_HOST_FUNCTIONS, BESIDE_OPERATIONS, LEAF_OPERATIONS, HOST_INTRINSICS;
    _ {
        global "__qlua_ret" (0, beside) => h::host_ret [Helper::Ret.binding()], ReturnMulti;
        global "__qlua_ret_tail" (0, beside) => h::host_ret_tail [Helper::RetTail.binding()];
        global "__qlua_ret_spread" (0, beside) => h::host_ret_spread [Helper::RetSpread.binding()];
        global "__qlua_take_extra" (0, beside) => h::host_take_extra [Helper::TakeExtra.binding()], TakeExtraReturns;
        global "__qlua_pack_tail" (0, beside) => h::host_pack_tail [Helper::PackTail.binding()], PackTrailingReturns;
        global "__qlua_pack_spread" (0, beside) => h::host_pack_spread [Helper::PackSpread.binding()];
        global "__qlua_append_tail" (0, beside) => h::host_append_tail [Helper::AppendTail.binding()];
        global "__qlua_append_spread" (0, beside) => h::host_append_spread [Helper::AppendSpread.binding()];
        global "print" (0, beside) => b::host_print;
        global "tostring" (1, beside) => b::host_tostring;
        global "tonumber" (1, beside) => b::host_tonumber;
        global "type" (1, leaf) => b::host_type;
        global "assert" (1, beside) => b::host_assert, ReturnMultiIfFirstHolds;
        global "error" (1, beside) => b::host_error;
        global "rawget" (2, leaf) => b::host_rawget;
        global "rawset" (3, beside) => b::host_rawset;
        global "rawequal" (2, leaf) => b::host_rawequal;
        global "rawlen" (1, leaf) => b::host_rawlen;
        global "setmetatable" (2, beside) => b::host_setmetatable, SetMetaDescriptor;
        global "getmetatable" (1, beside) => b::host_getmetatable;
        global "next" (1, beside) => b::host_next, RawNext;
        global "pairs" (1, beside) => b::host_pairs;
        global "ipairs" (1, beside) => b::host_ipairs;
        global "select" (1, beside) => bl::host_select, RestFrom;
        global "load" (1, beside) => bl::host_load [bl::LOAD_GLOBAL];
        global "loadfile" (1, beside) => bl::host_loadfile;
        global "dofile" (1, beside) => bl::host_dofile;
    }
    MATH {
        method "math_abs" (1, leaf) => m::host_math_abs as "abs", ExactAbs;
        method "math_acos" (1, leaf) => m::host_math_acos as "acos";
        method "math_asin" (1, leaf) => m::host_math_asin as "asin";
        method "math_atan" (1, leaf) => m::host_math_atan as "atan";
        method "math_ceil" (1, leaf) => m::host_math_ceil as "ceil", ExactCeil;
        method "math_cos" (1, leaf) => m::host_math_cos as "cos", FloatCos;
        method "math_deg" (1, leaf) => m::host_math_deg as "deg";
        method "math_exp" (1, leaf) => m::host_math_exp as "exp";
        method "math_floor" (1, leaf) => m::host_math_floor as "floor", ExactFloor;
        method "math_fmod" (2, leaf) => m::host_math_fmod as "fmod", FloatRemainderTruncated;
        method "math_log" (1, leaf) => m::host_math_log as "log";
        method "math_max" (1, leaf) => m::host_math_max as "max", ExactMax;
        method "math_min" (1, leaf) => m::host_math_min as "min", ExactMin;
        method "math_modf" (1, beside) => m::host_math_modf as "modf", FloatSplit;
        method "math_rad" (1, leaf) => m::host_math_rad as "rad";
        method "math_random" (0, beside) => m::host_math_random as "random";
        method "math_randomseed" (0, beside) => m::host_math_randomseed as "randomseed";
        method "math_sin" (1, leaf) => m::host_math_sin as "sin", FloatSin;
        method "math_sqrt" (1, leaf) => m::host_math_sqrt as "sqrt", FloatSqrt;
        method "math_tan" (1, leaf) => m::host_math_tan as "tan";
        method "math_tointeger" (1, leaf) => m::host_math_tointeger as "tointeger";
        method "math_type" (1, leaf) => m::host_math_type as "type";
        method "math_ult" (2, leaf) => m::host_math_ult as "ult";
    }
    COROUTINE {
        method "co_create" (1) => co::host_co_create as "create";
        method "co_resume" (1) => co::host_co_resume as "resume";
        method "co_yield" (0) => co::host_co_yield as "yield";
        method "co_status" (1) => co::host_co_status as "status";
        method "co_wrap_call" (0) => co::host_co_wrap_call;
        method "str_gmatch_next" (0, beside) => sp::host_str_gmatch_next;
        method "co_running" (0) => co::host_co_running as "running";
        method "co_isyieldable" (0) => co::host_co_isyieldable as "isyieldable";
        method "co_wrap" (1) => co::host_co_wrap as "wrap";
    }
    TABLE {
        method "tbl_insert" (2, beside) => tc::host_tbl_insert as "insert", SequenceAppendOneBased;
        method "tbl_remove" (1, beside) => tc::host_tbl_remove as "remove", SequenceRemoveOneBased;
        method "tbl_concat" (1, beside) => tc::host_tbl_concat as "concat", SequenceConcatOneBased;
        method "tbl_sort" (1, beside) => tc::host_tbl_sort as "sort";
        method "tbl_pack" (0, beside) => tc::host_tbl_pack as "pack";
        method "tbl_unpack" (1, beside) => tc::host_tbl_unpack as "unpack", SequenceUnpackOneBased;
        method "tbl_move" (4, beside) => tc::host_tbl_move as "move";
    }
    STRING {
        method "str_byte" (1, beside) => s::host_str_byte as "byte", StringByte;
        method "str_char" (0, leaf) => s::host_str_char as "char", StringChar;
        method "str_len" (1, leaf) => s::host_str_len as "len", StringLen;
        method "str_sub" (2, leaf) => s::host_str_sub as "sub", StringSliceOneBased;
        method "str_rep" (2, leaf) => s::host_str_rep as "rep", StringRep;
        method "str_reverse" (1, leaf) => s::host_str_reverse as "reverse";
        method "str_lower" (1, leaf) => s::host_str_lower as "lower";
        method "str_upper" (1, leaf) => s::host_str_upper as "upper";
        method "str_format" (1, beside) => host_str_format as "format", StringFormat;
        method "str_find" (2, beside) => sp::host_str_find as "find", StringFind;
        method "str_match" (2, beside) => sp::host_str_match as "match", StringMatch;
        method "str_gmatch" (2, beside) => host_str_gmatch as "gmatch", StringGmatch;
        method "str_gsub" (3, beside) => sp::host_str_gsub as "gsub", StringGsub;
    }
    IO {
        method "io_write" (0, beside) => o::host_io_write as "write";
        method "io_flush" (0, beside) => o::host_io_flush as "flush";
        method "io_read" (0, beside) => o::host_io_read as "read";
    }
    OS {
        method "os_clock" (0, beside) => o::host_os_clock as "clock";
        method "os_time" (0, beside) => o::host_os_time as "time";
        method "os_getenv" (1, beside) => o::host_os_getenv as "getenv";
        method "os_exit" (0, beside) => o::host_os_exit as "exit";
    }
    UTF8 {
        method "utf8_char" (0, beside) => o::host_utf8_char as "char";
        method "utf8_len" (1, beside) => o::host_utf8_len as "len";
        method "utf8_codepoint" (1, beside) => o::host_utf8_codepoint as "codepoint";
        method "utf8_codes" (1, beside) => o::host_utf8_codes as "codes";
    }
    _ {
        method "utf8_next" (2, beside) => o::host_utf8_next;
    }
    STRING_ARITH [super::METAMETHOD_NAMES[super::MetaHook::Index as usize]] {
        method "str_add" (2, beside) => sa::host_str_add as "__add";
        method "str_sub_mm" (2, beside) => sa::host_str_sub as "__sub";
        method "str_mul" (2, beside) => sa::host_str_mul as "__mul";
        method "str_div" (2, beside) => sa::host_str_div as "__div";
        method "str_idiv" (2, beside) => sa::host_str_idiv as "__idiv";
        method "str_mod" (2, beside) => sa::host_str_mod as "__mod";
        method "str_pow" (2, beside) => sa::host_str_pow as "__pow";
        method "str_unm" (1, beside) => sa::host_str_unm as "__unm";
    }
    _ {
        global "__qlua_take_extra1" (0, beside) => h::host_take_extra1 [Helper::TakeExtra1.binding()], TakeFirstExtraReturn;
        global "require" (1, beside) => pk::host_require;
        method "body_initialize" (0, beside) => super::host_body_initialize;
        method "library_initialize" (0, beside) => super::host_library_initialize;
    }
}
