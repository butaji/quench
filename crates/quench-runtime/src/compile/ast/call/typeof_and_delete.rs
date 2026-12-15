//! Call expression compilation: typeof and delete.

use super::*;
use crate::bytecode::Emit as _;

impl FunctionCompiler<'_, '_> {
    pub(in crate::compile::ast) fn unary(&mut self, value: &UnaryExpression<'_>) -> Register {
        if value.operator == UnaryOperator::Delete {
            return self.delete_expression(&value.argument);
        }
        if let Some(constant) = binding_time::unary(value) {
            return self.literal(constant);
        }
        let input = if value.operator == UnaryOperator::Typeof {
            self.typeof_operand(&value.argument)
        } else {
            self.expression(&value.argument)
        };
        let dst = self.reg();
        self.emit(
            Op::Unary,
            dst,
            input,
            Register::from_raw(0),
            value.operator as u32,
        );
        dst
    }

    /// The value `typeof` examines: an unresolvable name reads as undefined rather than
    /// throwing (ECMA-262 13.5.3.1 step 2), which `LoadNameTypeof` does.
    pub(in crate::compile::ast) fn typeof_operand(
        &mut self,
        argument: &Expression<'_>,
    ) -> Register {
        let operand = super::super::super::binding_time::evaluated(argument);
        if let Expression::Identifier(identifier) = operand {
            let atom = self.owner.atom(identifier.name.as_str());
            if !self.binds_name(atom) {
                let input = self.reg();
                let cache = self.owner.cache_site();
                self.emit(
                    Op::LoadNameTypeof,
                    input,
                    Register::from_raw(0),
                    Register::from_raw(cache),
                    atom.raw(),
                );
                return input;
            }
        }
        self.expression(operand)
    }

    /// `typeof x === "name"` and its `!==`, `==` and `!=` forms, either way round, for a name
    /// some value's `typeof` yields: the boolean of a `UNARY_TYPEOF_IS` test of `x`. Both
    /// operands are strings, so loose and strict equality agree, and the literal side has
    /// no effects to order. `None` for any other comparison.
    pub(in crate::compile::ast) fn typeof_test(
        &mut self,
        value: &BinaryExpression<'_>,
    ) -> Option<Register> {
        let negated = match value.operator {
            BinaryOperator::StrictEquality | BinaryOperator::Equality => false,
            BinaryOperator::StrictInequality | BinaryOperator::Inequality => true,
            _ => return None,
        };
        // `typeof a === typeof b`: each name is one kind's (`TYPEOF_NAMES`), so the names are
        // equal exactly when the kinds' indices are, compared as integers.
        if let (Expression::UnaryExpression(left), Expression::UnaryExpression(right)) =
            (value.left.without_parentheses(), value.right.without_parentheses())
            && left.operator == UnaryOperator::Typeof
            && right.operator == UnaryOperator::Typeof
        {
            return Some(self.typeof_pair_test(left, right, negated));
        }
        self.typeof_name_test(value, negated)
    }

    /// `typeof x` compared with a name literal: the boolean of the `UNARY_TYPEOF_IS` test that
    /// `x`'s kind answers. `None` when the comparison is not of that shape.
    fn typeof_name_test(&mut self, value: &BinaryExpression<'_>, negated: bool) -> Option<Register> {
        let (typeof_argument, operator) =
            match (value.left.without_parentheses(), value.right.without_parentheses()) {
                (Expression::UnaryExpression(unary), Expression::StringLiteral(name))
                | (Expression::StringLiteral(name), Expression::UnaryExpression(unary))
                    if unary.operator == UnaryOperator::Typeof =>
                {
                    (
                        &unary.argument,
                        crate::bytecode::typeof_test_operator(name.value.as_str(), negated)?,
                    )
                }
                _ => return None,
            };
        let input = self.typeof_operand(typeof_argument);
        let dst = self.reg();
        self.emit(Op::Unary, dst, input, Register::from_raw(0), operator);
        Some(dst)
    }

    /// The boolean of `typeof left === typeof right` (or `!==` when `negated`): the two kinds'
    /// indices compared as integers.
    fn typeof_pair_test(
        &mut self,
        left: &oxc_ast::ast::UnaryExpression<'_>,
        right: &oxc_ast::ast::UnaryExpression<'_>,
        negated: bool,
    ) -> Register {
        let left = self.typeof_index(&left.argument);
        let right = self.typeof_index(&right.argument);
        let operator = if negated {
            BinaryOperator::StrictInequality
        } else {
            BinaryOperator::StrictEquality
        };
        self.emit_binary(
            operator as u32,
            Operand::register(left),
            Operand::register(right),
        )
    }

    /// The index in `TYPEOF_NAMES` of `typeof argument`'s name (`UNARY_TYPEOF_INDEX`).
    pub(in crate::compile::ast) fn typeof_index(&mut self, argument: &Expression<'_>) -> Register {
        let input = self.typeof_operand(argument);
        let index = self.reg();
        self.emit(
            Op::Unary,
            index,
            input,
            Register::from_raw(0),
            crate::bytecode::UNARY_TYPEOF_INDEX,
        );
        index
    }

    pub(super) fn delete_expression(&mut self, argument: &Expression<'_>) -> Register {
        let (target, key) = match argument {
            Expression::ParenthesizedExpression(parenthesized) => {
                return self.delete_expression(&parenthesized.expression);
            }
            Expression::StaticMemberExpression(member)
                if matches!(&member.object, Expression::Super(_)) =>
            {
                return self.throw_super_delete(None);
            }
            Expression::ComputedMemberExpression(member)
                if matches!(&member.object, Expression::Super(_)) =>
            {
                return self.throw_super_delete(Some(&member.expression));
            }
            Expression::StaticMemberExpression(member) => {
                let target = self.expression(&member.object);
                let key = self.literal(Constant::String(member.property.name.as_str().into()));
                (target, key)
            }
            Expression::ComputedMemberExpression(member) => {
                let target = self.expression(&member.object);
                let key = self.expression(&member.expression);
                (target, key)
            }
            Expression::ChainExpression(chain) => return self.delete_chain(&chain.expression),
            Expression::Identifier(identifier) => return self.delete_name(identifier),
            other => {
                let _ = self.expression(other);
                return self.literal(Constant::Boolean(true));
            }
        };
        let dst = self.reg();
        self.emit_delete(dst, target, key, self.strict);
        dst
    }

    /// `delete name`: a SyntaxError in strict code, otherwise a binding deletion.
    fn delete_name(&mut self, identifier: &oxc_ast::ast::IdentifierReference<'_>) -> Register {
        if self.strict {
            self.owner
                .reject(identifier.span, "delete of an unqualified identifier");
            return self.literal(Constant::Undefined);
        }
        let atom = self.owner.atom(identifier.name.as_str());
        let result = self.reg();
        self.emit(
            Op::DeleteName,
            result,
            Register::from_raw(0),
            Register::from_raw(0),
            atom.raw(),
        );
        result
    }

    pub(super) fn throw_super_delete(&mut self, key: Option<&Expression<'_>>) -> Register {
        let receiver = self.reg();
        self.emit(
            Op::LoadThis,
            receiver,
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        if let Some(key) = key {
            self.expression(key);
        }
        let constructor = self.load_name(crate::bytecode::INTRINSIC_REFERENCE_ERROR_BINDING);
        let error = self.reg();
        self.emit(Op::Construct, error, constructor, constructor, 0);
        self.emit(
            Op::Throw,
            error,
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        self.literal(Constant::Undefined)
    }
}
