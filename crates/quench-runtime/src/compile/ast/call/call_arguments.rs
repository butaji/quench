//! Call expression compilation: call arguments.

use super::*;

impl FunctionCompiler<'_, '_> {
    /// `s.replace(/re/, y)`, `s.match(/re/)`, `s.search(/re/)` or `s.split(/re/, n)`: a
    /// method call whose first argument is a regexp literal, which the literal's instruction
    /// then names the callee of (`regexp_argument_literal`). Each later argument is one whose
    /// evaluation cannot suspend the frame (no `await` or `yield`): between the literal and
    /// the call the frame stays on the stack, so no other evaluation of the site in this frame
    /// can come between them (`Vm::regexp_literal_argument_of`).
    pub(super) fn regexp_argument_call(value: &CallExpression<'_>) -> bool {
        if value.optional {
            return false;
        }
        let Expression::StaticMemberExpression(member) = &value.callee else {
            return false;
        };
        if member.optional
            || !matches!(
                member.property.name.as_str(),
                "replace" | "match" | "search" | "split"
            )
        {
            return false;
        }
        if !matches!(value.arguments.first(), Some(Argument::RegExpLiteral(_))) {
            return false;
        }
        value
            .arguments
            .iter()
            .skip(1)
            .all(|argument| match argument {
                Argument::StringLiteral(_)
                | Argument::NumericLiteral(_)
                | Argument::BooleanLiteral(_)
                | Argument::NullLiteral(_)
                | Argument::Identifier(_)
                | Argument::FunctionExpression(_)
                | Argument::ArrowFunctionExpression(_) => true,
                Argument::TemplateLiteral(template) => template.expressions.is_empty(),
                _ => false,
            })
    }

    /// `f.apply(receiver, arguments)`, or of a rest alias (`compile::rest_alias`): passes the
    /// `arguments` binding on, never materialized then (`CallPlan::forwards_arguments`).
    pub(super) fn forwards_arguments(&self, value: &CallExpression<'_>) -> bool {
        matches!(&value.callee, Expression::StaticMemberExpression(member)
            if !member.optional && member.property.name == "apply")
            && matches!(
                value.arguments.as_slice(),
                [_, Argument::Identifier(arguments)] if self.names_arguments(arguments.name.as_str())
            )
    }

    pub(super) fn direct_eval_spread_call(&mut self, value: &CallExpression<'_>) -> Register {
        let (callee, this) = self.callee(&value.callee);
        let expanded_arguments = self.spread_arguments(&value.arguments);
        let base = self.regs.next_reg;
        let argument_array = self.reg();
        self.emit(
            Op::Move,
            argument_array,
            expanded_arguments,
            Register::from_raw(0),
            0,
        );
        let result = self.reg();
        let parameter_eval = self.parameters.context;
        let pc = self.emit(
            Op::CallArray,
            result,
            callee,
            this,
            crate::bytecode::ImmediateLayout::call_immediate(base, 1, true, parameter_eval),
        );
        self.record_lexical_binding_site(pc);
        result
    }

    pub(in crate::compile::ast) fn arguments(
        &mut self,
        values: &[Argument<'_>],
    ) -> (Register, u16) {
        self.arguments_with_regexp_callee(values, None)
    }

    /// The constant of a literal whose load has no observable effect.
    pub(super) fn primitive_literal(expression: &Expression<'_>) -> Option<Constant> {
        match expression {
            Expression::NumericLiteral(value) => Some(Constant::Number(value.value)),
            Expression::BooleanLiteral(value) => Some(Constant::Boolean(value.value)),
            Expression::NullLiteral(_) => Some(Constant::Null),
            _ => None,
        }
    }

    pub(in crate::compile::ast) fn has_spread(values: &[Argument<'_>]) -> bool {
        values
            .iter()
            .any(|argument| matches!(argument, Argument::SpreadElement(_)))
    }

    pub(in crate::compile::ast) fn spread_call(
        &mut self,
        callee: Register,
        this: Register,
        values: &[Argument<'_>],
    ) -> Register {
        // `f(...iterable)`: the call iterates its one spread itself (`Op::CallSpread`), so
        // an intact array passes its elements without an argument array.
        let (op, arguments) = match values {
            [Argument::SpreadElement(spread)] => {
                (Op::CallSpread, self.expression(&spread.argument))
            }
            _ => (Op::CallArray, self.spread_arguments(values)),
        };
        let base = self.regs.next_reg;
        let argument_array = self.reg();
        self.emit(
            Op::Move,
            argument_array,
            arguments,
            Register::from_raw(0),
            0,
        );
        let result = self.reg();
        self.emit(
            op,
            result,
            callee,
            this,
            crate::bytecode::ImmediateLayout::call_immediate(base, 1, false, false),
        );
        result
    }

    pub(in crate::compile::ast) fn spread_arguments(
        &mut self,
        values: &[Argument<'_>],
    ) -> Register {
        let elements = values
            .iter()
            .map(|argument| match argument {
                Argument::SpreadElement(spread) => AccumulatedElement::Spread(&spread.argument),
                argument => AccumulatedElement::Value(
                    argument.as_expression().expect("expression argument"),
                ),
            })
            .collect::<Vec<_>>();
        self.accumulated_array(&elements)
    }
}
