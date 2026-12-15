//! Fused comparisons: which operators' tests fuse into one compare-and-jump, and how a constant
//! operand moves to the right of its comparison.

use super::*;

/// Whether a test of `operator`'s result is one compare-and-jump (`JumpBinaryFalse`): the
/// relations, the equalities, `in` and `instanceof`, whose result is a boolean.
pub(super) fn fuses_with_jump(operator: oxc_ast::ast::BinaryOperator) -> bool {
    use oxc_ast::ast::BinaryOperator as B;
    matches!(
        operator,
        B::LessThan
            | B::LessEqualThan
            | B::GreaterThan
            | B::GreaterEqualThan
            | B::Equality
            | B::Inequality
            | B::StrictEquality
            | B::StrictInequality
            | B::In
            | B::Instanceof
    )
}

/// `fuses_with_jump` of an operator's bytecode number.
pub(crate) fn fuses_with_jump_operator(operator: u32) -> bool {
    use oxc_ast::ast::BinaryOperator as B;
    [
        B::LessThan,
        B::LessEqualThan,
        B::GreaterThan,
        B::GreaterEqualThan,
        B::Equality,
        B::Inequality,
        B::StrictEquality,
        B::StrictInequality,
        B::In,
        B::Instanceof,
    ]
    .into_iter()
    .any(|candidate| candidate as u32 == operator)
}

/// A comparison of a constant with a register, `C < r`, as the mirrored comparison of the
/// register with the constant, `r > C`: the forms the lane specializes take the constant on the
/// right. A constant is a primitive, so neither order has an effect to keep, and each relation
/// holds of its mirror exactly (NaN makes both false). Any other operation stays as it is.
pub(super) fn constant_right(op: u32, left: Operand, right: Operand) -> (u32, Operand, Operand) {
    use crate::bytecode::OperandKind;
    use oxc_ast::ast::BinaryOperator as B;
    if left.kind() != Some(OperandKind::Constant) || right.kind() != Some(OperandKind::Register) {
        return (op, left, right);
    }
    let mirrored = [
        (B::LessThan, B::GreaterThan),
        (B::GreaterThan, B::LessThan),
        (B::LessEqualThan, B::GreaterEqualThan),
        (B::GreaterEqualThan, B::LessEqualThan),
        (B::Equality, B::Equality),
        (B::Inequality, B::Inequality),
        (B::StrictEquality, B::StrictEquality),
        (B::StrictInequality, B::StrictInequality),
    ]
    .into_iter()
    .find(|(operator, _)| *operator as u32 == op);
    match mirrored {
        Some((_, mirror)) => (mirror as u32, right, left),
        None => (op, left, right),
    }
}
