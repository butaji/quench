//! Value classification and string primitives.

use super::{Res, arg};
use crate::value::{TAG_BIGINT, TAG_FUNC, TAG_STR, TAG_TABLE, Value};
use crate::vm::Vm;

macro_rules! tag_tests {
    ($($name:ident => $tag:expr;)*) => {$(
        pub fn $name(_vm: &mut Vm, a: &[Value]) -> Res {
            Ok(Value::bool(arg(a, 0).is($tag)))
        }
    )*};
}

tag_tests! {
    is_string => TAG_STR;
    is_table => TAG_TABLE;
    is_function => TAG_FUNC;
}

#[inline]
pub fn is_nil(_vm: &mut Vm, a: &[Value]) -> Res {
    Ok(Value::bool(arg(a, 0).is_nil()))
}

pub fn is_boolean(_vm: &mut Vm, a: &[Value]) -> Res {
    let v = arg(a, 0);
    Ok(Value::bool(v == Value::TRUE || v == Value::FALSE))
}

#[inline(always)]
pub fn is_number(_vm: &mut Vm, a: &[Value]) -> Res {
    let v = arg(a, 0);
    Ok(Value::bool(v.is_float() || v.is_int() || v.is(TAG_BIGINT)))
}
