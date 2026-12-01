use super::*;

impl<'a> Emit<'a> {
    pub(super) fn text(&self, text: &str) -> &'a str {
        self.allocator.alloc_str(text)
    }

    pub(super) fn one<T>(&self, item: T) -> ArenaVec<'a, T> {
        let mut items = ArenaVec::with_capacity_in(1, &self.allocator);
        items.push(item);
        items
    }

    pub(super) fn many<T>(&self, items: Vec<T>) -> ArenaVec<'a, T> {
        let mut list = ArenaVec::with_capacity_in(items.len(), &self.allocator);
        for item in items {
            list.push(item);
        }
        list
    }

    pub(super) fn identifier(&self, name: &str) -> Expression<'a> {
        Expression::new_identifier(self.span, self.text(name), &self.ast)
    }

    pub(super) fn string(&self, value: &str) -> Expression<'a> {
        Expression::new_string_literal(
            self.span,
            self.text(value),
            Some(self.text(&enums::quote(value)).into()),
            &self.ast,
        )
    }

    pub(super) fn number(&self, value: usize) -> Expression<'a> {
        let text = self.text(&value.to_string());
        Expression::new_numeric_literal(
            self.span,
            value as f64,
            Some(text.into()),
            NumberBase::Decimal,
            &self.ast,
        )
    }

    pub(super) fn void_zero(&self) -> Expression<'a> {
        let zero = self.number(0);
        Expression::new_unary_expression(self.span, UnaryOperator::Void, zero, &self.ast)
    }

    pub(super) fn typeof_(&self, operand: Expression<'a>) -> Expression<'a> {
        Expression::new_unary_expression(self.span, UnaryOperator::Typeof, operand, &self.ast)
    }

    pub(super) fn compare(
        &self,
        left: Expression<'a>,
        operator: BinaryOperator,
        right: Expression<'a>,
    ) -> Expression<'a> {
        Expression::new_binary_expression(self.span, left, operator, right, &self.ast)
    }

    pub(super) fn and(&self, left: Expression<'a>, right: Expression<'a>) -> Expression<'a> {
        Expression::new_logical_expression(self.span, left, LogicalOperator::And, right, &self.ast)
    }

    pub(super) fn or(&self, left: Expression<'a>, right: Expression<'a>) -> Expression<'a> {
        Expression::new_logical_expression(self.span, left, LogicalOperator::Or, right, &self.ast)
    }

    pub(super) fn conditional(
        &self,
        test: Expression<'a>,
        consequent: Expression<'a>,
        alternate: Expression<'a>,
    ) -> Expression<'a> {
        Expression::new_conditional_expression(self.span, test, consequent, alternate, &self.ast)
    }

    pub(super) fn member(&self, object: Expression<'a>, property: &str) -> Expression<'a> {
        let property = IdentifierName::new(self.span, self.text(property), &self.ast);
        Expression::new_static_member_expression(self.span, object, property, false, &self.ast)
    }

    pub(super) fn computed(&self, object: Expression<'a>, key: Expression<'a>) -> Expression<'a> {
        Expression::new_computed_member_expression(self.span, object, key, false, &self.ast)
    }

    pub(super) fn call(
        &self,
        callee: Expression<'a>,
        arguments: Vec<Expression<'a>>,
    ) -> Expression<'a> {
        let arguments: Vec<Argument<'a>> = arguments.into_iter().map(Argument::from).collect();
        Expression::new_call_expression(
            self.span,
            callee,
            None,
            self.many(arguments),
            false,
            &self.ast,
        )
    }

    pub(super) fn assign(&self, name: &str, value: Expression<'a>) -> Expression<'a> {
        let target = AssignmentTarget::new_assignment_target_identifier(
            self.span,
            self.text(name),
            &self.ast,
        );
        Expression::new_assignment_expression(
            self.span,
            AssignmentOperator::Assign,
            target,
            value,
            &self.ast,
        )
    }

    pub(super) fn declarator(&self, name: &str, init: Expression<'a>) -> VariableDeclarator<'a> {
        let id = BindingPattern::new_binding_identifier(self.span, self.text(name), &self.ast);
        VariableDeclarator::new(self.span, id, None, Some(init), false, &self.ast)
    }

    pub(super) fn variables(
        &self,
        kind: VariableDeclarationKind,
        declarators: Vec<VariableDeclarator<'a>>,
    ) -> Statement<'a> {
        Statement::new_variable_declaration(
            self.span,
            kind,
            self.many(declarators),
            false,
            &self.ast,
        )
    }

    pub(super) fn statement(&self, expression: Expression<'a>) -> Statement<'a> {
        Statement::new_expression_statement(self.span, expression, &self.ast)
    }
}
