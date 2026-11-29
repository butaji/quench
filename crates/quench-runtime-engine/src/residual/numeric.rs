//! The unboxed int32 operators of the standalone lowering, and their constant identities.

use cranelift_codegen::ir::{InstBuilder, Value, condcodes::IntCC, types};
use cranelift_frontend::FunctionBuilder;

/// The identities an operator with a constant operand folds to: `x | 0`, `x ^ 0`, `x + 0`,
/// `x & -1`, `x * 1`, `x << 0` are `x`; `x * 0` is 0.
pub(super) fn simplify(
    operator: u32,
    left: Value,
    left_constant: Option<i32>,
    right: Value,
    right_constant: Option<i32>,
) -> Option<Value> {
    use quench_runtime::vm::operations::binary_operator as op;
    if let Some(value) = simplify_right(operator, left, right_constant) {
        return Some(value);
    }
    if let Some(value) = simplify_left(operator, right, left_constant) {
        return Some(value);
    }
    match (operator, right_constant) {
        (op::Multiplication, Some(0)) => Some(right),
        _ => None,
    }
}

/// The identity a constant right operand makes: `x | 0 = x`, `x & -1 = x`, `x * 1 = x`, ...
fn simplify_right(operator: u32, left: Value, right: Option<i32>) -> Option<Value> {
    use quench_runtime::vm::operations::binary_operator as op;
    match (operator, right) {
        (op::BitwiseOR | op::BitwiseXOR | op::Addition, Some(0)) => Some(left),
        (op::Subtraction, Some(0)) => Some(left),
        (op::BitwiseAnd, Some(ALL_ONES)) => Some(left),
        (op::Multiplication, Some(1)) => Some(left),
        (op::ShiftLeft | op::ShiftRight | op::ShiftRightZeroFill, Some(0)) => Some(left),
        _ => None,
    }
}

/// The identity a constant left operand makes: `0 | x = x`, `-1 & x = x`, `1 * x = x`, `0 * x = 0`.
fn simplify_left(operator: u32, right: Value, left: Option<i32>) -> Option<Value> {
    use quench_runtime::vm::operations::binary_operator as op;
    match (operator, left) {
        (op::BitwiseOR | op::BitwiseXOR | op::Addition, Some(0)) => Some(right),
        (op::BitwiseAnd, Some(ALL_ONES)) => Some(right),
        (op::Multiplication, Some(1)) => Some(right),
        (op::Multiplication, Some(0)) => Some(right),
        _ => None,
    }
}

/// All ones: the bitwise-and identity (`x & -1 = x`).
const ALL_ONES: i32 = -1;

pub(super) fn binary_value(
    builder: &mut FunctionBuilder,
    operator: u32,
    left: Value,
    right: Value,
) -> Value {
    if let Some(cc) = comparison_cc(operator) {
        let condition = builder.ins().icmp(cc, left, right);
        return builder.ins().uextend(types::I32, condition);
    }
    arithmetic(builder, operator, left, right)
}

/// The value a shift, bitwise or arithmetic operator over two int32 values defines.
fn arithmetic(builder: &mut FunctionBuilder, operator: u32, left: Value, right: Value) -> Value {
    use quench_runtime::vm::operations::binary_operator as op;
    match operator {
        op::Addition => builder.ins().iadd(left, right),
        op::Subtraction => builder.ins().isub(left, right),
        op::Multiplication => builder.ins().imul(left, right),
        op::Remainder => builder.ins().srem(left, right),
        op::ShiftLeft | op::ShiftRight | op::ShiftRightZeroFill => {
            shift(builder, operator, left, right)
        }
        op::BitwiseOR | op::BitwiseXOR | op::BitwiseAnd => bitwise(builder, operator, left, right),
        _ => builder.ins().iconst(types::I32, 0),
    }
}

fn shift(builder: &mut FunctionBuilder, operator: u32, left: Value, right: Value) -> Value {
    use quench_runtime::vm::operations::binary_operator as op;
    match operator {
        op::ShiftLeft => builder.ins().ishl(left, right),
        op::ShiftRight => builder.ins().sshr(left, right),
        _ => builder.ins().ushr(left, right),
    }
}

fn bitwise(builder: &mut FunctionBuilder, operator: u32, left: Value, right: Value) -> Value {
    use quench_runtime::vm::operations::binary_operator as op;
    match operator {
        op::BitwiseOR => builder.ins().bor(left, right),
        op::BitwiseXOR => builder.ins().bxor(left, right),
        _ => builder.ins().band(left, right),
    }
}

fn comparison_cc(operator: u32) -> Option<IntCC> {
    use quench_runtime::vm::operations::binary_operator as op;
    Some(match operator {
        op::Equality | op::StrictEquality => IntCC::Equal,
        op::Inequality | op::StrictInequality => IntCC::NotEqual,
        op::LessThan => IntCC::SignedLessThan,
        op::LessEqualThan => IntCC::SignedLessThanOrEqual,
        op::GreaterThan => IntCC::SignedGreaterThan,
        op::GreaterEqualThan => IntCC::SignedGreaterThanOrEqual,
        _ => return None,
    })
}

pub(super) fn intcc(operator: u32) -> IntCC {
    comparison_cc(operator).unwrap_or(IntCC::Equal)
}

pub(super) fn inverse(cc: IntCC) -> IntCC {
    match cc {
        IntCC::Equal => IntCC::NotEqual,
        IntCC::NotEqual => IntCC::Equal,
        IntCC::SignedLessThan => IntCC::SignedGreaterThanOrEqual,
        IntCC::SignedLessThanOrEqual => IntCC::SignedGreaterThan,
        IntCC::SignedGreaterThan => IntCC::SignedLessThanOrEqual,
        IntCC::SignedGreaterThanOrEqual => IntCC::SignedLessThan,
        other => other,
    }
}
