//! The admission walk: the statements and expressions of the program, visited as they are admitted.

use super::*;

impl<'a> VisitMut<'a> for Admit<'a, '_> {
    fn visit_statements(&mut self, statements: &mut ArenaVec<'a, Statement<'a>>) {
        let input = std::mem::replace(statements, ArenaVec::new_in(&self.allocator));
        *statements = self.statements(input, None);
    }

    fn visit_class(&mut self, class: &mut Class<'a>) {
        self.class_members(class);
        walk_mut::walk_class(self, class);
    }

    fn visit_expression(&mut self, expression: &mut Expression<'a>) {
        if !self.const_enums.is_empty()
            && let Some((enumeration, member)) = enum_member_read(expression)
            && let Some(value) = self
                .const_enums
                .get(enumeration)
                .and_then(|members| members.get(member))
        {
            let span = expression.span();
            *expression = enum_ast::constant(self.allocator, span, value);
            return;
        }
        walk_mut::walk_expression(self, expression);
    }

    /// `x! = v`, `(x as T) = v`: the target is the expression the assertion wraps.
    fn visit_simple_assignment_target(&mut self, target: &mut SimpleAssignmentTarget<'a>) {
        if let Some(inner) = target.get_expression_mut() {
            match plain_target(inner.take_in(&self.allocator)) {
                Ok(plain) => *target = plain,
                Err(expression) => *inner = expression,
            }
        }
        walk_mut::walk_simple_assignment_target(self, target);
    }

    fn visit_block_statement(&mut self, block: &mut BlockStatement<'a>) {
        let lexical = std::mem::replace(&mut self.lexical, true);
        walk_mut::walk_block_statement(self, block);
        self.lexical = lexical;
    }

    fn visit_function_body(&mut self, body: &mut FunctionBody<'a>) {
        let lexical = std::mem::replace(&mut self.lexical, false);
        walk_mut::walk_function_body(self, body);
        self.lexical = lexical;
    }
}
