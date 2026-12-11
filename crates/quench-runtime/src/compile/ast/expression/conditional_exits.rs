//! Expression compilation: conditional exits.

use super::*;

impl FunctionCompiler<'_, '_> {
    /// The jumps `value`'s test takes to its false edge; control falls through where it is
    /// truthy. A test applies only ToBoolean to `value`, which has no effects, so `&&`, `||`
    /// and `!` become jumps between their operands' own tests instead of a materialized
    /// result tested once more (`false_exits`, `true_exits`).
    pub(in crate::compile::ast) fn condition(&mut self, value: &Expression<'_>) -> ConditionExits {
        match self.constant_exits(value) {
            Some(exits) => exits,
            None => self.false_exits(value),
        }
    }

    /// The jumps taken when `value` is falsy; control falls through when it is truthy.
    pub(super) fn false_exits(&mut self, value: &Expression<'_>) -> ConditionExits {
        match value {
            Expression::ParenthesizedExpression(inner) => self.false_exits(&inner.expression),
            Expression::LogicalExpression(logical) if logical.operator == LogicalOperator::And => {
                let mut exits = self.false_exits(&logical.left);
                exits.extend(self.false_exits(&logical.right));
                exits
            }
            Expression::LogicalExpression(logical) if logical.operator == LogicalOperator::Or => {
                let truthy = self.true_exits(&logical.left);
                let exits = self.false_exits(&logical.right);
                self.patch_exits(&truthy);
                exits
            }
            Expression::UnaryExpression(unary) if unary.operator == UnaryOperator::LogicalNot => {
                self.true_exits(&unary.argument)
            }
            _ => smallvec::smallvec![self.false_exit(value)],
        }
    }

    /// The jumps taken when `value` is truthy; control falls through when it is falsy.
    pub(super) fn true_exits(&mut self, value: &Expression<'_>) -> ConditionExits {
        match value {
            Expression::ParenthesizedExpression(inner) => self.true_exits(&inner.expression),
            Expression::LogicalExpression(logical) if logical.operator == LogicalOperator::Or => {
                let mut exits = self.true_exits(&logical.left);
                exits.extend(self.true_exits(&logical.right));
                exits
            }
            Expression::LogicalExpression(logical) if logical.operator == LogicalOperator::And => {
                let falsy = self.false_exits(&logical.left);
                let exits = self.true_exits(&logical.right);
                self.patch_exits(&falsy);
                exits
            }
            Expression::UnaryExpression(unary) if unary.operator == UnaryOperator::LogicalNot => {
                self.false_exits(&unary.argument)
            }
            // A comparison's true edge is its fused test's fall-through, then a jump: the
            // comparison is never made into a boolean that a second test reads again, so every
            // tier decides it as the one compare-and-jump `false_exit` emits.
            Expression::BinaryExpression(binary) if fuses_with_jump(binary.operator) => {
                let skip = self.false_exit(value);
                let taken = self.emit(Op::Jump, 0, 0, 0, 0);
                self.patch(skip);
                smallvec::smallvec![taken]
            }
            _ => {
                let test = self.expression(value);
                smallvec::smallvec![self.emit(Op::JumpTrue, test, 0, 0, 0)]
            }
        }
    }

    /// Patches every jump of `exits` to the next instruction.
    pub(in crate::compile::ast) fn patch_exits(&mut self, exits: &[usize]) {
        for &exit in exits {
            self.patch(exit);
        }
    }

    /// The single jump a test that is no `&&`, `||` or `!` takes when `value` is falsy.
    pub(super) fn false_exit(&mut self, value: &Expression<'_>) -> usize {
        // Only a comparison fuses with its jump: an arithmetic or bitwise result (`if (i & 3)`)
        // is a Number every tier makes in its own row, whose truthiness `JumpFalse` tests.
        if let Expression::BinaryExpression(binary) = value
            && fuses_with_jump(binary.operator)
        {
            if let Some(test) = self.typeof_test(binary) {
                return self.emit(Op::JumpFalse, test, 0, 0, 0);
            }
            let (left, right) = self.binary_operands(binary);
            let (operator, left, right) = constant_right(binary.operator as u32, left, right);
            return self.emit(Op::JumpBinaryFalse, operator as u16, left.0, right.0, 0);
        }
        // `!x` is false exactly when `x` is truthy, and ToBoolean has no effects.
        if let Expression::UnaryExpression(unary) = value
            && unary.operator == UnaryOperator::LogicalNot
        {
            let test = self.expression(&unary.argument);
            return self.emit(Op::JumpTrue, test, 0, 0, 0);
        }
        let test = self.expression(value);
        self.emit(Op::JumpFalse, test, 0, 0, 0)
    }

    /// A loop test's exit edges, or none when the test is a literal that is always true.
    pub(in crate::compile::ast) fn loop_condition(
        &mut self,
        value: &Expression<'_>,
    ) -> Option<ConditionExits> {
        (!binding_time::always_truthy(value)).then(|| self.condition(value))
    }
}
