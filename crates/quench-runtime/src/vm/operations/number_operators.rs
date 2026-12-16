//! The Number operator table: which binary operators are numeric, and what each computes on
//! two Numbers. The interpreter, its native emitters and the compiler's static fold all read
//! these definitions, so a constant folded at parse is the value the interpreter computes.

use super::*;

/// A comparison operator applied to two numbers, or to two integers, which compare as the
/// numbers they denote.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn number_comparison<T: PartialOrd>(op: u32, a: T, b: T) -> bool {
    NumberRelation::from_operator(op)
        .expect("comparison operators end at GreaterEqualThan")
        .apply(&mut PartialOrderStage, a, b)
}

pub(super) const FIRST_NUMERIC_BINARY_OPERATOR: u32 = BinaryOperator::Addition as u32;
pub(super) const LAST_NUMERIC_BINARY_OPERATOR: u32 = BinaryOperator::BitwiseAnd as u32;
pub(super) const NUMERIC_BINARY_OPERATOR_COUNT: usize =
    (LAST_NUMERIC_BINARY_OPERATOR - FIRST_NUMERIC_BINARY_OPERATOR + 1) as usize;
pub(super) const NUMERIC_BINARY_OPERATORS: [BinaryOperator; NUMERIC_BINARY_OPERATOR_COUNT] = [
    BinaryOperator::Addition,
    BinaryOperator::Subtraction,
    BinaryOperator::Multiplication,
    BinaryOperator::Division,
    BinaryOperator::Remainder,
    BinaryOperator::Exponential,
    BinaryOperator::ShiftLeft,
    BinaryOperator::ShiftRight,
    BinaryOperator::ShiftRightZeroFill,
    BinaryOperator::BitwiseOR,
    BinaryOperator::BitwiseXOR,
    BinaryOperator::BitwiseAnd,
];

#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn numeric_binary_operator(immediate: u32) -> Option<BinaryOperator> {
    let index = immediate.checked_sub(FIRST_NUMERIC_BINARY_OPERATOR)? as usize;
    let operator = *NUMERIC_BINARY_OPERATORS.get(index)?;
    (operator as u32 == immediate).then_some(operator)
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn is_numeric_binary_operator(immediate: u32) -> bool {
    (FIRST_NUMERIC_BINARY_OPERATOR..=LAST_NUMERIC_BINARY_OPERATOR).contains(&immediate)
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn numeric_number_result(operator: BinaryOperator, left: f64, right: f64) -> f64 {
    if let Some(operation) = NumberArithmetic::from_operator(operator as u32) {
        return number_arithmetic_result(operation, left, right);
    }
    if let Some(operation) = NumberBitwise::from_operator(operator as u32) {
        let left = crate::value::number_to_i32(left);
        let right = crate::value::number_to_i32(right);
        return number_bitwise_f64_result(operation, left, right);
    }
    match operator {
        BinaryOperator::Remainder => remainder(left, right),
        BinaryOperator::Exponential => exponentiate(left, right),
        _ => unreachable!("numeric operator table only contains numeric operators"),
    }
}

/// Operator `op` on two Numbers known before run time, as the interpreter computes it: a
/// comparison's boolean, or a numeric operator's Number; `None` for any other operator. The
/// compiler folds static operands through this (`compile::binding_time`).
pub fn static_number_binary(op: u32, left: f64, right: f64) -> Option<Constant> {
    if op <= LAST_COMPARISON_OPERATOR {
        return Some(Constant::Boolean(number_comparison(op, left, right)));
    }
    Some(Constant::Number(numeric_number_result(
        numeric_binary_operator(op)?,
        left,
        right,
    )))
}

#[quench_macros::test_visible]
/// Both operands' ToNumeric where each is a Number or an immediate primitive (`undefined`,
/// `null`, a Boolean), whose ToPrimitive is itself, so no guest code runs: the operands a
/// numeric operator computes as Numbers. The deleted marker is no value but a hole whose
/// read continues on the prototype chain, so it declines.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(in crate::vm) fn immediate_number_pair(left: Value, right: Value) -> Option<(f64, f64)> {
    // A heap operand, a string's above all, is the common miss: one tag test declines it.
    if left.is_heap() || right.is_heap() || left.is_deleted() || right.is_deleted() {
        return None;
    }
    Some((left.immediate_number()?, right.immediate_number()?))
}

/// ToNumber of an int32 Number, a Boolean or `null` as an int32: `None` for any other value.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn immediate_int(value: Value) -> Option<i32> {
    value.as_int().or_else(|| {
        if value == Value::TRUE {
            Some(1)
        } else if value == Value::FALSE || value == Value::NULL {
            Some(0)
        } else {
            None
        }
    })
}

impl Vm {
    /// A numeric operator or a relational comparison of operands that are Numbers or
    /// immediate primitives (`undefined`, `null`, a Boolean): their ToPrimitive is themselves
    /// and their ToNumeric is `Value::immediate_number`, which runs no guest code, so they
    /// compute as those Numbers. Equality compares types first, and a heap operand may convert
    /// through guest code: `None` leaves both to the caller.
    pub fn immediate_binary(&mut self, op: u32, left: Value, right: Value) -> Option<Value> {
        // Int32 operands, a Boolean and `null` among them (`a + true`, `flags | null`), compute as
        // int32s (`integer_binary`), as two int32 Numbers do. Only a numeric or relational operator:
        // an equality compares types first, which `integer_binary`'s relations would not.
        if let (Some(a), Some(b)) = (immediate_int(left), immediate_int(right))
            && (numeric_binary_operator(op).is_some()
                || RelationalOperator::from_immediate(op).is_some())
            && let Some(value) = super::integer_binary(op, a, b)
        {
            return Some(value);
        }
        let (left, right) = immediate_number_pair(left, right)?;
        match RelationalOperator::from_immediate(op) {
            Some(relation) => Some(Value::boolean(relation.compare_numbers(left, right))),
            None => self.number_binary(op, Value::number(left), Value::number(right)),
        }
    }
}
