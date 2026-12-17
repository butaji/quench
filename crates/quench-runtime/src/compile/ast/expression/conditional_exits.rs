//! JS truth tests and fused comparison branches.

use super::*;
use crate::bytecode::{ConditionCompiler, Operations as _, Pc, Test};

impl FunctionCompiler<'_, '_> {
    pub(in crate::compile::ast) fn condition(&mut self, value: &Expression<'_>) -> ConditionExits {
        self.constant_exits(value)
            .unwrap_or_else(|| self.condition_exits(value, false))
    }

    /// A loop test's exit edges, or none when the test is a literal that is always true.
    pub(in crate::compile::ast) fn loop_condition(
        &mut self,
        value: &Expression<'_>,
    ) -> Option<ConditionExits> {
        (!binding_time::always_truthy(value)).then(|| self.condition(value))
    }

    /// A `boolean_test` logical expression's value: its condition's exits load `true` and `false`.
    pub(in crate::compile::ast) fn boolean_register(&mut self, value: &Expression<'_>) -> Register {
        let dst = self.reg();
        self.boolean_value(value, |compiler, truth| compiler.load_boolean(dst, truth));
        dst
    }

    /// Loads the Boolean `truth` into `dst`.
    pub(in crate::compile::ast) fn load_boolean(&mut self, dst: Register, truth: bool) {
        let id = self.owner.constant(Constant::Boolean(truth));
        self.emit(Op::LoadConst, dst, Register::from_raw(0), Register::from_raw(0), id);
    }
}

impl<'a> ConditionCompiler<Expression<'a>> for FunctionCompiler<'_, '_> {
    fn test_form<'e>(value: &'e Expression<'a>) -> Test<'e, Expression<'a>> {
        match value {
            Expression::ParenthesizedExpression(inner) => Test::Inner(&inner.expression),
            Expression::LogicalExpression(logical) => match logical.operator {
                LogicalOperator::And => Test::And(&logical.left, &logical.right),
                LogicalOperator::Or => Test::Or(&logical.left, &logical.right),
                _ => Test::Leaf,
            },
            Expression::UnaryExpression(unary) if unary.operator == UnaryOperator::LogicalNot => {
                Test::Not(&unary.argument)
            }
            _ => Test::Leaf,
        }
    }

    fn boolean_leaf(value: &Expression<'a>) -> bool {
        matches!(value, Expression::BinaryExpression(binary) if fuses_with_jump(binary.operator))
    }

    fn patch_test(&mut self, jump: Pc) {
        self.patch(jump.into());
    }

    fn unconditional_jump(&mut self) -> Pc {
        self.jump(Pc::UNPATCHED)
    }

    fn truth_jump(&mut self, value: &Expression<'a>, when: bool) -> Pc {
        let test = self.expression(value);
        self.jump_if(test, 0, when, Pc::UNPATCHED)
    }

    fn comparison_exit(&mut self, value: &Expression<'a>) -> Option<Pc> {
        let Expression::BinaryExpression(binary) = value else {
            return None;
        };
        if !fuses_with_jump(binary.operator) {
            return None;
        }
        if let Some(test) = self.typeof_test(binary) {
            return Some(self.jump_if(test, 0, false, Pc::UNPATCHED));
        }
        let (left, right) = self.binary_operands(binary);
        let (operator, left, right) = constant_right(binary.operator as u32, left, right);
        Some(self.jump_unless(operator, left, right, Pc::UNPATCHED))
    }
}
