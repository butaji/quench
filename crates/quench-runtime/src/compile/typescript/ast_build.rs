//! The AST building helpers the TypeScript namespace and enum emitters share: an arena, a
//! builder and a span, with the declarator and assignment forms both emit.

use oxc_allocator::{Allocator, Vec as ArenaVec};
use oxc_ast::{ast::*, builder::AstBuilder};
use oxc_span::Span;

pub(super) struct Emit<'a> {
    pub(super) allocator: &'a Allocator,
    pub(super) ast: AstBuilder<'a>,
    pub(super) span: Span,
}

impl<'a> Emit<'a> {
    pub(super) fn new(allocator: &'a Allocator, span: Span) -> Self {
        Self {
            allocator,
            ast: AstBuilder::new(allocator),
            span,
        }
    }

    pub(super) fn text(&self, text: &str) -> &'a str {
        self.allocator.alloc_str(text)
    }

    /// A string literal of `value`, with its source text quoted.
    pub(super) fn string_literal(&self, value: &str) -> Expression<'a> {
        Expression::new_string_literal(
            self.span,
            self.text(value),
            Some(self.text(&super::enums::quote(value)).into()),
            &self.ast,
        )
    }

    /// `object.property`.
    pub(super) fn member(&self, object: Expression<'a>, property: &str) -> Expression<'a> {
        let property = IdentifierName::new(self.span, self.text(property), &self.ast);
        Expression::new_static_member_expression(self.span, object, property, false, &self.ast)
    }

    pub(super) fn one<T>(&self, item: T) -> ArenaVec<'a, T> {
        let mut items = ArenaVec::with_capacity_in(1, &self.allocator);
        items.push(item);
        items
    }

    pub(super) fn declarator(
        &self,
        name: &str,
        init: Option<Expression<'a>>,
    ) -> VariableDeclarator<'a> {
        let id = BindingPattern::new_binding_identifier(self.span, self.text(name), &self.ast);
        VariableDeclarator::new(self.span, id, None, init, false, &self.ast)
    }

    pub(super) fn static_target(
        &self,
        object: Expression<'a>,
        property: &str,
    ) -> AssignmentTarget<'a> {
        let property = IdentifierName::new(self.span, self.text(property), &self.ast);
        AssignmentTarget::new_static_member_expression(
            self.span, object, property, false, &self.ast,
        )
    }

    pub(super) fn declare(
        &self,
        kind: VariableDeclarationKind,
        name: &str,
        init: Option<Expression<'a>>,
    ) -> Statement<'a> {
        Statement::new_variable_declaration(
            self.span,
            kind,
            self.one(self.declarator(name, init)),
            false,
            &self.ast,
        )
    }

    pub(super) fn var_declaration(
        &self,
        kind: VariableDeclarationKind,
        name: &str,
        init: Option<Expression<'a>>,
    ) -> Declaration<'a> {
        Declaration::new_variable_declaration(
            self.span,
            kind,
            self.one(self.declarator(name, init)),
            false,
            &self.ast,
        )
    }

    pub(super) fn assign(
        &self,
        left: AssignmentTarget<'a>,
        right: Expression<'a>,
    ) -> Expression<'a> {
        Expression::new_assignment_expression(
            self.span,
            AssignmentOperator::Assign,
            left,
            right,
            &self.ast,
        )
    }

    pub(super) fn export(&self, declaration: Declaration<'a>) -> Statement<'a> {
        Statement::new_export_declaration(self.span, declaration, &self.ast)
    }

    pub(super) fn identifier(&self, name: &str) -> Expression<'a> {
        Expression::new_identifier(self.span, self.text(name), &self.ast)
    }

    pub(super) fn parenthesized(&self, expression: Expression<'a>) -> Expression<'a> {
        Expression::new_parenthesized_expression(self.span, expression, &self.ast)
    }

    pub(super) fn statement(&self, expression: Expression<'a>) -> Statement<'a> {
        Statement::new_expression_statement(self.span, expression, &self.ast)
    }
}
