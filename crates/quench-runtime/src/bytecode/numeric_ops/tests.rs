use super::*;
use oxc_ast::ast::BinaryOperator;

#[test]
fn selector_is_the_inverse_of_the_catalog() {
    assert_eq!(
        specialized_numeric_op(BinaryOperator::Addition as u32),
        Some(Op::NumericAdd)
    );
    assert_eq!(
        specialized_numeric_op(BinaryOperator::Multiplication as u32),
        Some(Op::NumericMultiply)
    );
    assert_eq!(
        specialized_numeric_op(BinaryOperator::Subtraction as u32),
        None
    );
    assert_eq!(specialized_numeric_op(u32::MAX), None);
    for code in 0..=LAST_BINARY_OPERATOR {
        if let Some(op) = specialized_numeric_op(code) {
            assert_eq!(op.immediate_role().fixed_binary_operator(), Some(code));
        }
    }
}
