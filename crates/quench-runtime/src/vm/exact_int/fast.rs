//! Fast-path inline numeric evaluators for extended operators (`exact_int` helpers).

use super::*;

#[inline]
pub(in crate::vm) fn fast_extended_i32(op: u32, a: i32, b: i32) -> Option<Value> {
    fast_extended_i32_arith(op, a, b).or_else(|| fast_extended_i32_bitwise(op, a, b))
}

#[inline]
fn fast_extended_i32_arith(op: u32, a: i32, b: i32) -> Option<Value> {
    Some(match op {
        BINARY_OP_EXACT_ADD => Value::integer(a.checked_add(b)?),
        BINARY_OP_EXACT_SUB => Value::integer(a.checked_sub(b)?),
        BINARY_OP_EXACT_MUL => Value::integer(a.checked_mul(b)?),
        BINARY_OP_FLOOR_DIVIDE => Value::integer(floor_div_i32(a, b)?),
        BINARY_OP_FLOOR_REMAINDER => Value::integer(floor_rem_i32(a, b)?),
        BINARY_OP_FLOAT_DIV => Value::from_float_bits64((f64::from(a) / f64::from(b)).to_bits()),
        BINARY_OP_FLOAT_POW => {
            Value::from_float_bits64(exponentiate(f64::from(a), f64::from(b)).to_bits())
        }
        _ => return None,
    })
}

#[inline]
fn fast_extended_i32_bitwise(op: u32, a: i32, b: i32) -> Option<Value> {
    Some(Value::integer(match op {
        BINARY_OP_INT64_AND => a & b,
        BINARY_OP_INT64_OR => a | b,
        BINARY_OP_INT64_XOR => a ^ b,
        BINARY_OP_INT64_SHL => {
            i32::try_from(Shift::<true>.exact(i64::from(a), i64::from(b))).ok()?
        }
        BINARY_OP_INT64_SHR => {
            i32::try_from(Shift::<false>.exact(i64::from(a), i64::from(b))).ok()?
        }
        _ => return None,
    }))
}

#[inline]
fn floor_div_i32(a: i32, b: i32) -> Option<i32> {
    if b == 0 || (a == i32::MIN && b == -1) {
        return None;
    }
    let (q, r) = (a / b, a % b);
    Some(q - i32::from(r != 0 && (r ^ b) < 0))
}

#[inline]
fn floor_rem_i32(a: i32, b: i32) -> Option<i32> {
    if b == 0 || (a == i32::MIN && b == -1) {
        return None;
    }
    let r = a % b;
    Some(if r != 0 && (r ^ b) < 0 { r + b } else { r })
}

#[inline]
pub(super) fn fast_extended_f64(op: u32, a: f64, b: f64) -> Option<Value> {
    let result = match op {
        BINARY_OP_EXACT_ADD => a + b,
        BINARY_OP_EXACT_SUB => a - b,
        BINARY_OP_EXACT_MUL => a * b,
        BINARY_OP_FLOAT_DIV => a / b,
        BINARY_OP_FLOAT_POW => exponentiate(a, b),
        BINARY_OP_FLOOR_DIVIDE => floor_div_f64(a, b),
        BINARY_OP_FLOOR_REMAINDER => floor_rem_f64(a, b),
        _ => return None,
    };
    Some(Value::from_float_bits64(result.to_bits()))
}

pub(super) fn exact_int64_binary(
    op: u32,
    left: i64,
    right: i64,
) -> Option<Result<i64, &'static str>> {
    Some(match op {
        BINARY_OP_EXACT_ADD => match crate::staged::host_rows::ParsedNumber::Int(left)
            .add(crate::staged::host_rows::ParsedNumber::Int(right))
        {
            crate::staged::host_rows::ParsedNumber::Int(sum) => Ok(sum),
            crate::staged::host_rows::ParsedNumber::Float(_) => unreachable!(),
        },
        BINARY_OP_EXACT_SUB => Ok(left.wrapping_sub(right)),
        BINARY_OP_EXACT_MUL => Ok(left.wrapping_mul(right)),
        BINARY_OP_FLOOR_DIVIDE => floor_div_i64(left, right).ok_or("attempt to divide by zero"),
        BINARY_OP_FLOOR_REMAINDER => floor_rem_i64(left, right).ok_or("attempt to perform 'n%0'"),
        _ => return None,
    })
}
