//! Single-monomorphization mutable AST visitor over `oxc_ast_visit::VisitMut`.

use super::WalkControl;
use oxc_allocator::Vec as ArenaVec;
use oxc_ast::ast::{
    ArrowFunctionExpression, BlockStatement, Class, Expression, Function, FunctionBody,
    MethodDefinition, ObjectProperty, Program, PropertyDefinition, SimpleAssignmentTarget, Statement,
};
use oxc_ast_visit::{VisitMut, walk_mut};
use oxc_span::Span;
use oxc_syntax::scope::ScopeFlags;

/// AST node kinds that mutable compiler passes hook.
#[repr(u8)]
#[derive(Clone, Copy)]
pub(crate) enum MutKind {
    Span,
    Statement,
    Statements,
    Class,
    Expression,
    SimpleAssignmentTarget,
    BlockStatement,
    FunctionBody,
    MethodDefinition,
    PropertyDefinition,
    ObjectProperty,
    ArrowFunctionExpression,
    Function,
}

/// Bitset of [`MutKind`] values a mutable visitor intercepts.
#[derive(Clone, Copy)]
pub(crate) struct MutMask(u16);

impl MutMask {
    pub(crate) const fn of(kinds: &[MutKind]) -> Self {
        let mut bits = 0u16;
        let mut i = 0;
        while i < kinds.len() {
            bits |= 1u16 << (kinds[i] as u8);
            i += 1;
        }
        Self(bits)
    }

    const fn has(self, kind: MutKind) -> bool {
        (self.0 & (1u16 << (kind as u8))) != 0
    }
}

macro_rules! mut_trait_methods {
    ($($method:ident($($arg:ident: $ty:ty),*);)*) => {
        pub(crate) trait AstMutVisitor<'a> {
            fn mask(&self) -> MutMask;

            $(
                fn $method(&mut self, $($arg: $ty),*) -> WalkControl {
                    let _ = ($($arg,)*);
                    WalkControl::Continue
                }
            )*
        }
    };
}

mut_trait_methods! {
    visit_span(span: &mut Span);
    visit_statement(statement: &mut Statement<'a>);
    visit_statements(statements: &mut ArenaVec<'a, Statement<'a>>);
    visit_class(class: &mut Class<'a>);
    visit_expression(expression: &mut Expression<'a>);
    visit_simple_assignment_target(target: &mut SimpleAssignmentTarget<'a>);
    visit_block_statement(block: &mut BlockStatement<'a>);
    visit_function_body(body: &mut FunctionBody<'a>);
    visit_method_definition(method: &mut MethodDefinition<'a>);
    visit_property_definition(property: &mut PropertyDefinition<'a>);
    visit_object_property(property: &mut ObjectProperty<'a>);
    visit_arrow_function_expression(arrow: &mut ArrowFunctionExpression<'a>);
    visit_function(function: &mut Function<'a>, flags: ScopeFlags);
}

struct AstWalkMut<'v, 'a> {
    visitor: &'v mut dyn AstMutVisitor<'a>,
    mask: MutMask,
}

impl<'v, 'a> AstWalkMut<'v, 'a> {
    fn new(visitor: &'v mut dyn AstMutVisitor<'a>) -> Self {
        let mask = visitor.mask();
        Self { visitor, mask }
    }
}

macro_rules! delegate_mut {
    ($($method:ident($($arg:ident: $ty:ty),+) => $kind:ident, $walk:path;)*) => {
        impl<'a> VisitMut<'a> for AstWalkMut<'_, 'a> {
            $(
                fn $method(&mut self, $($arg: $ty),+) {
                    if self.mask.has(MutKind::$kind)
                        && self.visitor.$method($($arg),+) != WalkControl::Continue
                    {
                        return;
                    }
                    $walk(self, $($arg),+);
                }
            )*
        }
    };
}

delegate_mut! {
    visit_span(span: &mut Span) => Span, walk_mut::walk_span;
    visit_statement(statement: &mut Statement<'a>) => Statement, walk_mut::walk_statement;
    visit_statements(statements: &mut ArenaVec<'a, Statement<'a>>) => Statements, walk_mut::walk_statements;
    visit_class(class: &mut Class<'a>) => Class, walk_mut::walk_class;
    visit_expression(expression: &mut Expression<'a>) => Expression, walk_mut::walk_expression;
    visit_simple_assignment_target(target: &mut SimpleAssignmentTarget<'a>) => SimpleAssignmentTarget, walk_mut::walk_simple_assignment_target;
    visit_block_statement(block: &mut BlockStatement<'a>) => BlockStatement, walk_mut::walk_block_statement;
    visit_function_body(body: &mut FunctionBody<'a>) => FunctionBody, walk_mut::walk_function_body;
    visit_method_definition(method: &mut MethodDefinition<'a>) => MethodDefinition, walk_mut::walk_method_definition;
    visit_property_definition(property: &mut PropertyDefinition<'a>) => PropertyDefinition, walk_mut::walk_property_definition;
    visit_object_property(property: &mut ObjectProperty<'a>) => ObjectProperty, walk_mut::walk_object_property;
    visit_arrow_function_expression(arrow: &mut ArrowFunctionExpression<'a>) => ArrowFunctionExpression, walk_mut::walk_arrow_function_expression;
    visit_function(function: &mut Function<'a>, flags: ScopeFlags) => Function, walk_mut::walk_function;
}

pub(crate) fn visit_program<'a>(visitor: &mut dyn AstMutVisitor<'a>, program: &mut Program<'a>) {
    VisitMut::visit_program(&mut AstWalkMut::new(visitor), program);
}

pub(crate) fn visit_statement<'a>(
    visitor: &mut dyn AstMutVisitor<'a>,
    statement: &mut Statement<'a>,
) {
    VisitMut::visit_statement(&mut AstWalkMut::new(visitor), statement);
}

pub(crate) fn visit_expression<'a>(
    visitor: &mut dyn AstMutVisitor<'a>,
    expression: &mut Expression<'a>,
) {
    VisitMut::visit_expression(&mut AstWalkMut::new(visitor), expression);
}

pub(crate) fn walk_block_statement<'a>(
    visitor: &mut dyn AstMutVisitor<'a>,
    block: &mut BlockStatement<'a>,
) {
    walk_mut::walk_block_statement(&mut AstWalkMut::new(visitor), block);
}

pub(crate) fn walk_function_body<'a>(
    visitor: &mut dyn AstMutVisitor<'a>,
    body: &mut FunctionBody<'a>,
) {
    walk_mut::walk_function_body(&mut AstWalkMut::new(visitor), body);
}
