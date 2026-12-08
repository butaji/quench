use super::*;

impl FunctionCompiler<'_, '_> {
    /// `left ?? right` computed into `result`, which the caller allocated: the left operand lands
    /// there and is tested in place, and the right operand, when it runs, replaces it.
    pub(super) fn coalesce_into(
        &mut self,
        value: &oxc_ast::ast::LogicalExpression<'_>,
        debug_name: Option<Atom>,
        result: Register,
    ) {
        self.expression_into_named(&value.left, debug_name, result);
        let use_right_from_null = self.jump_strictly(result, Constant::Null, true);
        let use_left = self.jump_strictly(result, Constant::Undefined, false);
        self.patch(use_right_from_null);
        self.expression_into_named(&value.right, debug_name, result);
        self.patch_instruction(use_left, self.code.len() as u32);
    }

    /// Computes `expression` into `dst` by its parts where its value is one of theirs: a
    /// parenthesized expression's, a sequence's last element's, a conditional's arm's
    /// (`conditional_into`). Whether it did; `expression_into_named` computes any other form.
    pub(super) fn compose_into(
        &mut self,
        expression: &Expression<'_>,
        debug_name: Option<Atom>,
        dst: Register,
    ) -> bool {
        match expression {
            Expression::ParenthesizedExpression(value) => {
                self.expression_into_named(&value.expression, debug_name, dst)
            }
            Expression::SequenceExpression(value) => {
                let last = self.discard_leading(value);
                self.expression_into_named(last, debug_name, dst);
            }
            Expression::ConditionalExpression(value) => {
                self.conditional_into(value, debug_name, dst)
            }
            _ => return false,
        }
        true
    }

    pub(super) fn sequence_expression(
        &mut self,
        sequence: &oxc_ast::ast::SequenceExpression<'_>,
        debug_name: Option<Atom>,
    ) -> Register {
        let last = self.discard_leading(sequence);
        self.expression_with_debug_name(last, debug_name)
    }

    /// Runs every element of `sequence` but the last for its effects, and returns the last, whose
    /// value is the sequence's.
    pub(super) fn discard_leading<'s, 'a>(
        &mut self,
        sequence: &'s oxc_ast::ast::SequenceExpression<'a>,
    ) -> &'s Expression<'a> {
        let (last, discarded) = sequence
            .expressions
            .split_last()
            .expect("a sequence has an element");
        for expression in discarded {
            // A discarded element's temporaries are dead once it has run, as a statement's
            // are (`release_temporaries`): a minified body's long comma chains otherwise keep
            // every element's registers, past what liveness and frame registers cover
            // (`ROOT_MAP_REGISTERS`).
            let temporaries = self.next_reg;
            self.effect_expression(expression);
            self.next_reg = temporaries;
        }
        last
    }
}
