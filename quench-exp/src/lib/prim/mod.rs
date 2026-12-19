//! The standard library's primitives: the small generic Rust functions QuenchCode's library
//! (`qc/lib/*.qc`) is written over. Each takes its argument values and returns one value; the
//! library's semantics (argument checks, defaults, results) live in QuenchCode.
//!
//! `for_prims!` is the one list: QuenchCode name, Rust function, and the cost of its fast path in
//! x86-64 instructions (the number a library function's cost is summed from).

pub mod base;
pub mod error;
pub mod num;
pub mod string;
pub mod text;

use crate::value::Value;
use crate::vm::Vm;

pub type Res = Result<Value, Value>;

/// Argument `i` of a primitive's call (nil past the end).
#[inline(always)]
pub fn arg(a: &[Value], i: usize) -> Value {
    a.get(i).copied().unwrap_or(Value::NIL)
}

/// The integer argument `i`: primitives are called with the integers the library checked.
#[inline(always)]
pub fn int(vm: &mut Vm, a: &[Value], i: usize) -> i64 {
    match Vm::number(arg(a, i)) {
        Some(crate::vm::N::I(n)) => n,
        _ => unreachable_arg(vm, i),
    }
}

#[cold]
fn unreachable_arg(_vm: &mut Vm, i: usize) -> i64 {
    panic!("library primitive: argument {i} is not an integer")
}

/// Invokes `$m! { extra... ; "name" path cost, ... }` with every library primitive.
macro_rules! for_prims {
    ($m:path $(, $extra:tt)*) => {
        $m! {
            $($extra)* ;
            "integer?" lib::prim::num::is_integer 3,
            "float?" lib::prim::num::is_float 3,
            "to-num" lib::prim::num::to_num 6,
            "to-int" lib::prim::num::to_int 8,
            "float->int" lib::prim::num::float_to_int 6,
            "float-floor" lib::prim::num::float_floor 8,
            "ftrunc" lib::prim::num::ftrunc 3,
            "float-ceil" lib::prim::num::float_ceil 8,
            "fsqrt" lib::prim::num::fsqrt 3,
            "fsin" lib::prim::num::fsin 20,
            "fcos" lib::prim::num::fcos 20,
            "ftan" lib::prim::num::ftan 20,
            "fasin" lib::prim::num::fasin 20,
            "facos" lib::prim::num::facos 20,
            "fatan2" lib::prim::num::fatan2 20,
            "fexp" lib::prim::num::fexp 20,
            "fln" lib::prim::num::fln 20,
            "flog2" lib::prim::num::flog2 20,
            "flog10" lib::prim::num::flog10 20,
            "fabs" lib::prim::num::fabs 3,
            "frem" lib::prim::num::frem 20,
            "trunc-rem" lib::prim::num::trunc_rem 6,
            "ult" lib::prim::num::ult 4,
            "arg-error" lib::prim::error::arg_error 0,
            "lib-error" lib::prim::error::lib_error 0,
            "fail" qc::primitives::fail 1,
            "to-string" lib::prim::base::to_string 40,
            "to-number" lib::prim::base::to_number 15,
            "parse-radix" lib::prim::base::parse_radix 30,
            "where" lib::prim::base::where_at 60,
            "write" lib::prim::base::write 30,
            "raw-equal" lib::prim::base::raw_equal 12,
            "raw-len" lib::prim::base::raw_len 10,
            "raw-get" lib::prim::base::raw_get 20,
            "raw-set" lib::prim::base::raw_set 30,
            "get-metatable" lib::prim::base::get_metatable 8,
            "set-metatable" lib::prim::base::set_metatable 12,
            "metafield" lib::prim::base::metafield 60,
            "next*" lib::prim::base::next 40,
            "lib-len" lib::prim::base::lib_len 10,
            "spread*" lib::prim::base::spread 30,
            "to-str" lib::prim::string::to_str 4,
            "str-len" lib::prim::string::len 6,
            "str-sub" lib::prim::string::sub 60,
            "str-byte" lib::prim::string::byte 8,
            "str-char" lib::prim::string::char 50,
            "str-prefix?" lib::prim::string::has_prefix 10,
            "str-lower" lib::prim::string::lower 60,
            "str-upper" lib::prim::string::upper 60,
            "str-reverse" lib::prim::string::reverse 60,
            "str-rep" lib::prim::string::rep 60,
            "str-join" lib::prim::string::join 60,
            "nil?" lib::prim::text::is_nil 2,
            "boolean?" lib::prim::text::is_boolean 4,
            "number?" lib::prim::text::is_number 4,
            "string?" lib::prim::text::is_string 2,
            "table?" lib::prim::text::is_table 2,
            "function?" lib::prim::text::is_function 2,
        }
    };
}
pub(crate) use for_prims;
