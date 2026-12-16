//! The admission walk: the statements and expressions of the program, visited as they are admitted.

use super::*;

impl<'a> AstMutVisitor<'a> for Admit<'a, '_> {
    fn mask(&self) -> MutMask {
        MutMask::of(&[
            MutKind::Statements,
            MutKind::Class,
            MutKind::Expression,
            MutKind::SimpleAssignmentTarget,
            MutKind::BlockStatement,
            MutKind::FunctionBody,
        ])
    }

    fn visit_statements(&mut self, statements: &mut ArenaVec<'a, Statement<'a>>) -> WalkControl {
        let input = std::mem::replace(statements, ArenaVec::new_in(&self.allocator));
        *statements = self.statements(input, None);
        WalkControl::Skip
    }

    fn visit_class(&mut self, class: &mut Class<'a>) -> WalkControl {
        self.class_members(class);
        WalkControl::Continue
    }

    fn visit_expression(&mut self, expression: &mut Expression<'a>) -> WalkControl {
        if !self.const_enums.is_empty()
            && let Some((enumeration, member)) = enum_member_read(expression)
            && let Some(value) = self
                .const_enums
                .get(enumeration)
                .and_then(|members| members.get(member))
        {
            let span = expression.span();
            *expression = enum_ast::constant(self.allocator, span, value);
            return WalkControl::Skip;
        }
        WalkControl::Continue
    }

    /// `x! = v`, `(x as T) = v`: the target is the expression the assertion wraps.
    fn visit_simple_assignment_target(
        &mut self,
        target: &mut SimpleAssignmentTarget<'a>,
    ) -> WalkControl {
        if let Some(inner) = target.get_expression_mut() {
            match plain_target(inner.take_in(&self.allocator)) {
                Ok(plain) => *target = plain,
                Err(expression) => *inner = expression,
            }
        }
        WalkControl::Continue
    }

    fn visit_block_statement(&mut self, block: &mut BlockStatement<'a>) -> WalkControl {
        let lexical = std::mem::replace(&mut self.lexical, true);
        mut_visit::walk_block_statement(self, block);
        self.lexical = lexical;
        WalkControl::Skip
    }

    fn visit_function_body(&mut self, body: &mut FunctionBody<'a>) -> WalkControl {
        let lexical = std::mem::replace(&mut self.lexical, false);
        mut_visit::walk_function_body(self, body);
        self.lexical = lexical;
        WalkControl::Skip
    }
}
