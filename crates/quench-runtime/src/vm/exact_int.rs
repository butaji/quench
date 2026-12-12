//! Exact 64-bit signed integer arithmetic, exact int/float comparisons, floor division,
//! logical 64-bit shifts, concatenation, and value equality without implicit JS coercions.

use super::operations::{
    BINARY_OP_CONCAT, BINARY_OP_EXACT_ADD, BINARY_OP_EXACT_MUL, BINARY_OP_EXACT_SUB,
    BINARY_OP_FLOAT_DIV, BINARY_OP_FLOAT_POW, BINARY_OP_FLOOR_DIVIDE, BINARY_OP_FLOOR_REMAINDER,
    BINARY_OP_INT64_AND, BINARY_OP_INT64_OR, BINARY_OP_INT64_SHL, BINARY_OP_INT64_SHR,
    BINARY_OP_INT64_XOR, BINARY_OP_VALUE_EQUAL, BINARY_OP_VALUE_NOT_EQUAL, exponentiate,
};
use super::wtf16::JsString;
use super::*;
use crate::value::NumericPair;
use std::cmp::Ordering;

/// `-2^63`: exact minimum `i64` representable in binary64.
const I64_MIN_AS_F64: f64 = -9223372036854775808.0;
/// `2^63`: exact value strictly above every `i64`.
const I64_MAX_PLUS_ONE_AS_F64: f64 = 9223372036854775808.0;
const U64_SHIFT_WIDTH: u64 = i64::BITS as u64;

/// Exact total order between an `i64` and an `f64`, returning `None` only for `NaN`.
#[inline]
pub(crate) fn exact_int64_float_cmp(int: i64, float: f64) -> Option<Ordering> {
    if float.is_nan() {
        return None;
    }
    if float < I64_MIN_AS_F64 {
        return Some(Ordering::Greater);
    }
    if float >= I64_MAX_PLUS_ONE_AS_F64 {
        return Some(Ordering::Less);
    }
    let truncated = float.trunc();
    match int.cmp(&(truncated as i64)) {
        Ordering::Equal => truncated.partial_cmp(&float),
        ordering => Some(ordering),
    }
}

/// Floored signed 64-bit integer division (`floor(left / right)`), wrapping `i64::MIN / -1`.
#[inline]
pub(crate) const fn floor_div_i64(left: i64, right: i64) -> Option<i64> {
    if right == 0 {
        return None;
    }
    if left == i64::MIN && right == -1 {
        return Some(i64::MIN);
    }
    let quotient = left / right;
    let remainder = left % right;
    let adjust = (remainder != 0 && (remainder ^ right) < 0) as i64;
    Some(quotient - adjust)
}

/// Floored signed 64-bit integer remainder, matching `floor_div_i64`.
#[inline]
pub(crate) const fn floor_rem_i64(left: i64, right: i64) -> Option<i64> {
    if right == 0 {
        return None;
    }
    if left == i64::MIN && right == -1 {
        return Some(0);
    }
    let remainder = left % right;
    if remainder != 0 && (remainder ^ right) < 0 {
        Some(remainder + right)
    } else {
        Some(remainder)
    }
}

/// Floored floating-point division `floor(left / right)`.
#[inline]
pub(crate) fn floor_div_f64(left: f64, right: f64) -> f64 {
    (left / right).floor()
}

/// Floored floating-point remainder `left - floor(left / right) * right`.
#[inline]
pub(crate) fn floor_rem_f64(left: f64, right: f64) -> f64 {
    let mut rem = left % right;
    if (rem > 0.0 && right < 0.0) || (rem < 0.0 && right > 0.0) {
        rem += right;
    }
    rem
}

/// Logical 64-bit left shift; negative counts shift right, and magnitudes >= 64 yield 0.
#[inline]
pub(crate) const fn shift_left_i64(value: i64, shift: i64) -> i64 {
    if shift < 0 {
        return shift_right_u64(value as u64, shift.unsigned_abs());
    }
    shift_left_u64(value as u64, shift as u64)
}

/// Logical 64-bit right shift; negative counts shift left, and magnitudes >= 64 yield 0.
#[inline]
pub(crate) const fn shift_right_i64(value: i64, shift: i64) -> i64 {
    if shift < 0 {
        return shift_left_u64(value as u64, shift.unsigned_abs());
    }
    shift_right_u64(value as u64, shift as u64)
}

#[inline]
const fn shift_left_u64(value: u64, amount: u64) -> i64 {
    if amount >= U64_SHIFT_WIDTH {
        0
    } else {
        (value << (amount as u32)) as i64
    }
}

#[inline]
const fn shift_right_u64(value: u64, amount: u64) -> i64 {
    if amount >= U64_SHIFT_WIDTH {
        0
    } else {
        (value >> (amount as u32)) as i64
    }
}

#[inline]
const fn extended_bitwise_i64(op: u32, left: i64, right: i64) -> i64 {
    match op {
        BINARY_OP_INT64_AND => left & right,
        BINARY_OP_INT64_OR => left | right,
        BINARY_OP_INT64_XOR => left ^ right,
        BINARY_OP_INT64_SHL => shift_left_i64(left, right),
        BINARY_OP_INT64_SHR => shift_right_i64(left, right),
        _ => panic!("bitwise operator already matched"),
    }
}

/// Exact integer value of an `f64` that is finite, integral, and in `[i64::MIN, i64::MAX]`.
#[inline]
pub(crate) fn float_to_exact_int64(float: f64) -> Option<i64> {
    if !float.is_finite()
        || float.fract() != 0.0
        || float < I64_MIN_AS_F64
        || float >= I64_MAX_PLUS_ONE_AS_F64
    {
        return None;
    }
    Some(float as i64)
}

impl Vm {
    /// Materializes `value` inline when in `i32`, otherwise in a heap `Cell::ExactInt64`.
    #[inline]
    pub(crate) fn exact_int64(&mut self, value: i64) -> Value {
        if let Ok(small) = i32::try_from(value) {
            Value::integer(small)
        } else {
            self.heap.alloc_exact_int64(value)
        }
    }

    /// Reads an exact signed 64-bit integer from an inline `i32` or `Cell::ExactInt64`.
    #[inline]
    pub(crate) fn as_exact_int64(&self, value: Value) -> Option<i64> {
        if let Some(small) = value.as_int() {
            return Some(i64::from(small));
        }
        match self.heap.get(value) {
            Some(Cell::ExactInt64(exact)) => Some(*exact),
            _ => None,
        }
    }

    #[inline]
    pub(crate) fn is_exact_integer(&self, value: Value) -> bool {
        self.as_exact_int64(value).is_some()
    }

    /// Converts an exact integer or integral binary64 float in `i64` range to `i64`.
    #[inline]
    pub(crate) fn value_to_integer(&self, value: Value) -> Option<i64> {
        self.as_exact_int64(value)
            .or_else(|| value.as_number().and_then(float_to_exact_int64))
    }

    /// Numeric value as `f64` from either a `Number` or `Cell::ExactInt64`.
    #[inline]
    pub(crate) fn exact_number_as_f64(&self, value: Value) -> Option<f64> {
        value
            .as_number()
            .or_else(|| self.as_exact_int64(value).map(|exact| exact as f64))
    }

    /// Equality without implicit cross-type coercion (`ExactInt64` compares mathematically with `f64`).
    #[inline]
    pub(crate) fn value_equal(&self, left: Value, right: Value) -> bool {
        if left == right {
            return !left.as_number().is_some_and(f64::is_nan);
        }
        if let (Some(l), Some(r)) = (self.heap.string(left), self.heap.string(right)) {
            return l == r;
        }
        if left.is_direct_object_family() && right.is_direct_object_family() {
            return false;
        }
        self.value_equal_numeric(left, right)
    }

    fn value_equal_numeric(&self, left: Value, right: Value) -> bool {
        if let Some(l) = self.as_exact_int64(left) {
            if let Some(r) = self.as_exact_int64(right) {
                return l == r;
            }
            return right
                .as_number()
                .is_some_and(|r| exact_int64_float_cmp(l, r) == Some(Ordering::Equal));
        }
        if let Some(r) = self.as_exact_int64(right) {
            return left
                .as_number()
                .is_some_and(|l| exact_int64_float_cmp(r, l) == Some(Ordering::Equal));
        }
        match (left.as_number(), right.as_number()) {
            (Some(l), Some(r)) => l == r,
            _ => false,
        }
    }

    /// Total/partial ordering of two numbers (including `ExactInt64`) or two strings.
    pub(crate) fn value_compare_exact(&self, left: Value, right: Value) -> Option<Ordering> {
        if let (Some(l), Some(r)) = (self.as_exact_int64(left), self.as_exact_int64(right)) {
            return Some(l.cmp(&r));
        }
        if let (Some(l), Some(r)) = (self.as_exact_int64(left), right.as_number()) {
            return exact_int64_float_cmp(l, r);
        }
        if let (Some(l), Some(r)) = (left.as_number(), self.as_exact_int64(right)) {
            return exact_int64_float_cmp(r, l).map(Ordering::reverse);
        }
        if let (Some(l), Some(r)) = (left.as_number(), right.as_number()) {
            return l.partial_cmp(&r);
        }
        if let (Some(l), Some(r)) = (self.heap.string(left), self.heap.string(right)) {
            return Some(l.order(r));
        }
        None
    }

    /// Zero-allocation numeric fast path for extended binary operators on inline `i32`/`f64` operands.
    #[inline]
    pub(in crate::vm) fn extended_number_binary(
        &self,
        op: u32,
        left: Value,
        right: Value,
    ) -> Option<Value> {
        self.extended_number_binary_classified(op, Value::numeric_pair(left, right))
    }

    /// `extended_number_binary` of operands already classified into `pair`.
    #[inline(always)]
    pub(in crate::vm) fn extended_number_binary_classified(
        &self,
        op: u32,
        pair: NumericPair,
    ) -> Option<Value> {
        if let NumericPair::Ints(a, b) = pair {
            return fast_extended_i32(op, a, b);
        }
        let (a, b) = pair.as_doubles()?;
        fast_extended_f64(op, a, b)
    }

    /// Zero-allocation fast path for extended binary operators without guest calls or throws.
    #[inline]
    pub(in crate::vm) fn extended_binary_without_guest(
        &mut self,
        p: &ResidualProgram,
        op: u32,
        left: Value,
        right: Value,
    ) -> Option<Value> {
        if let Some(value) = self.extended_number_binary(op, left, right) {
            return Some(value);
        }
        match op {
            BINARY_OP_CONCAT => self.extended_concat_without_guest(p, left, right),
            BINARY_OP_INT64_AND
            | BINARY_OP_INT64_OR
            | BINARY_OP_INT64_XOR
            | BINARY_OP_INT64_SHL
            | BINARY_OP_INT64_SHR => {
                let (l, r) = (self.value_to_integer(left)?, self.value_to_integer(right)?);
                Some(self.exact_int64(extended_bitwise_i64(op, l, r)))
            }
            _ => self.extended_arith_without_guest(op, left, right),
        }
    }

    fn extended_arith_without_guest(
        &mut self,
        op: u32,
        left: Value,
        right: Value,
    ) -> Option<Value> {
        if let (Some(l), Some(r)) = (self.as_exact_int64(left), self.as_exact_int64(right)) {
            let result = exact_int64_binary(op, l, r)?.ok()?;
            return Some(self.exact_int64(result));
        }
        let (l, r) = (
            self.exact_number_as_f64(left)?,
            self.exact_number_as_f64(right)?,
        );
        fast_extended_f64(op, l, r)
    }

    fn extended_concat_without_guest(
        &mut self,
        p: &ResidualProgram,
        left: Value,
        right: Value,
    ) -> Option<Value> {
        if self.heap.is_string(left) && self.heap.is_string(right) {
            return self.concatenate(p, left, right).ok();
        }
        let (l, r) = (
            self.value_to_concat_string(left)?,
            self.value_to_concat_string(right)?,
        );
        Some(self.heap.alloc_string(l.concat(&r)))
    }

    /// Full evaluator for extended binary operators (`BINARY_OP_VALUE_EQUAL..=LAST_BINARY_OPERATOR`).
    #[inline(never)]
    pub(in crate::vm) fn extended_binary(
        &mut self,
        p: &ResidualProgram,
        op: u32,
        left: Value,
        right: Value,
    ) -> Result<Value, JsError> {
        match op {
            BINARY_OP_VALUE_EQUAL | BINARY_OP_VALUE_NOT_EQUAL => {
                let negated = op == BINARY_OP_VALUE_NOT_EQUAL;
                if let Some(res) = self.try_eq_meta_hook(p, left, right) {
                    return res.map(|equal| Value::boolean(equal != negated));
                }
                Ok(Value::boolean(self.value_equal(left, right) != negated))
            }
            BINARY_OP_CONCAT => self.extended_concat(p, left, right),
            BINARY_OP_INT64_AND
            | BINARY_OP_INT64_OR
            | BINARY_OP_INT64_XOR
            | BINARY_OP_INT64_SHL
            | BINARY_OP_INT64_SHR => self.extended_bitwise(p, op, left, right),
            _ => self.extended_arithmetic(p, op, left, right),
        }
    }

    fn extended_arithmetic(
        &mut self,
        p: &ResidualProgram,
        op: u32,
        left: Value,
        right: Value,
    ) -> Result<Value, JsError> {
        if let (Some(l), Some(r)) = (self.as_exact_int64(left), self.as_exact_int64(right))
            && let Some(result) = exact_int64_binary(op, l, r)
        {
            return match result {
                Ok(value) => Ok(self.exact_int64(value)),
                Err(message) => Err(self.range_error(p, message.into())),
            };
        }
        if let (Some(l), Some(r)) = (self.exact_number_as_f64(left), self.exact_number_as_f64(right))
        {
            return Ok(fast_extended_f64(op, l, r).expect("arithmetic operator produces double"));
        }
        if let Some(hook) = extended_op_meta_hook(op)
            && let Some(result) = self.try_binary_meta_hook(p, hook, left, right)
        {
            return result;
        }
        Err(self.type_error(p, "attempt to perform arithmetic on a non-number".into()))
    }

    fn extended_bitwise(
        &mut self,
        p: &ResidualProgram,
        op: u32,
        left: Value,
        right: Value,
    ) -> Result<Value, JsError> {
        if let (Some(l), Some(r)) = (self.value_to_integer(left), self.value_to_integer(right)) {
            return Ok(self.exact_int64(extended_bitwise_i64(op, l, r)));
        }
        if let Some(hook) = extended_op_meta_hook(op)
            && let Some(result) = self.try_binary_meta_hook(p, hook, left, right)
        {
            return result;
        }
        Err(self.type_error(p, "number has no integer representation".into()))
    }

    fn extended_concat(
        &mut self,
        p: &ResidualProgram,
        left: Value,
        right: Value,
    ) -> Result<Value, JsError> {
        if let Some(res) = self.extended_concat_without_guest(p, left, right) {
            return Ok(res);
        }
        if let Some(result) = self.try_binary_meta_hook(p, super::MetaHook::Concat, left, right) {
            return result;
        }
        Err(self.type_error(p, "attempt to concatenate a non-string value".into()))
    }

    fn value_to_concat_string(&mut self, value: Value) -> Option<JsString> {
        if let Some(text) = self.heap.string(value) {
            return Some(text.clone());
        }
        if let Some(exact) = self.as_exact_int64(value) {
            return Some(JsString::from(exact.to_string()));
        }
        value.as_number().map(JsString::from_number)
    }

    /// Extended unary exact integer/sequence/bitwise evaluation (`UNARY_OP_*` and `ExactInt64`).
    pub(in crate::vm) fn extended_unary(
        &mut self,
        p: &ResidualProgram,
        op: u32,
        value: Value,
    ) -> Option<Result<Value, JsError>> {
        match op {
            crate::bytecode::UNARY_OP_EXACT_NEG => Some(self.exact_unary_neg(p, value)),
            crate::bytecode::UNARY_OP_INT64_NOT => Some(self.exact_unary_not(p, value)),
            crate::bytecode::UNARY_OP_SEQUENCE_LENGTH => Some(self.sequence_border(p, value)),
            _ => None,
        }
    }

    fn exact_unary_neg(&mut self, p: &ResidualProgram, value: Value) -> Result<Value, JsError> {
        if let Some(int) = self.as_exact_int64(value) {
            return Ok(self.exact_int64(int.wrapping_neg()));
        }
        if let Some(float) = value.as_number() {
            return Ok(Value::from_float_bits64((-float).to_bits()));
        }
        if let Some(result) = self.try_unary_meta_hook(p, super::MetaHook::Neg, value) {
            return result;
        }
        Err(self.type_error(p, "attempt to perform arithmetic on a non-number".into()))
    }

    fn exact_unary_not(&mut self, p: &ResidualProgram, value: Value) -> Result<Value, JsError> {
        if let Some(int) = self.value_to_integer(value) {
            return Ok(self.exact_int64(!int));
        }
        if let Some(result) = self.try_unary_meta_hook(p, super::MetaHook::BitNot, value) {
            return result;
        }
        Err(self.type_error(p, "number has no integer representation".into()))
    }
}

const EXTENDED_META_HOOKS: &[(u32, super::MetaHook)] = &[
    (BINARY_OP_EXACT_ADD, super::MetaHook::Add),
    (BINARY_OP_EXACT_SUB, super::MetaHook::Sub),
    (BINARY_OP_EXACT_MUL, super::MetaHook::Mul),
    (BINARY_OP_FLOAT_DIV, super::MetaHook::Div),
    (BINARY_OP_FLOOR_DIVIDE, super::MetaHook::FloorDiv),
    (BINARY_OP_FLOOR_REMAINDER, super::MetaHook::Mod),
    (BINARY_OP_FLOAT_POW, super::MetaHook::Pow),
    (BINARY_OP_INT64_AND, super::MetaHook::BitAnd),
    (BINARY_OP_INT64_OR, super::MetaHook::BitOr),
    (BINARY_OP_INT64_XOR, super::MetaHook::BitXor),
    (BINARY_OP_INT64_SHL, super::MetaHook::Shl),
    (BINARY_OP_INT64_SHR, super::MetaHook::Shr),
];

const fn extended_op_meta_hook(op: u32) -> Option<super::MetaHook> {
    let mut index = 0;
    while index < EXTENDED_META_HOOKS.len() {
        let (candidate, hook) = EXTENDED_META_HOOKS[index];
        if candidate == op {
            return Some(hook);
        }
        index += 1;
    }
    None
}

mod fast;
pub(super) use fast::fast_extended_i32;
use fast::{exact_int64_binary, fast_extended_f64};

#[cfg(test)]
#[path = "exact_int/tests.rs"]
mod tests;
