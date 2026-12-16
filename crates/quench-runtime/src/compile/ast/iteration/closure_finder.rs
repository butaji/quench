//! Loops: whether a loop's closures may outlive the iteration that captured its bindings.

use super::*;
use crate::compile::ast_visit::{self, AstInterests, AstKind, AstMask, AstVisitor, WalkControl};

/// Finds whether a loop may make a closure that outlives the iteration it captured, so the
/// loop's bindings need a copy of the environment per iteration (`CloneEnv`). A closure that is
/// the initial value of a `let` or `const` declared in the loop's body, whose binding is only
/// ever called (`Function::prototype_unobservable`), and that makes no closure itself, dies with
/// its iteration in strict code: the binding is the value's only home and is out of scope at the
/// next iteration, and no legacy `caller` hands it out. It reads the iteration's bindings while
/// they are current, so it needs no copy.
struct IterationClosureFinder<'s> {
    /// The closures that may die with their iteration (`Compiler::prototype_unobservable`),
    /// none in sloppy code.
    call_only: Option<&'s StartSet>,
    /// Inside the loop's head, whose bindings each iteration copies: any closure there counts.
    head: bool,
}

impl<'s> IterationClosureFinder<'s> {
    fn new(call_only: Option<&'s StartSet>) -> Self {
        Self {
            call_only,
            head: true,
        }
    }

    fn body(&mut self, body: &Statement<'_>) -> bool {
        self.head = false;
        let found = ast_visit::visit_statement(self, body);
        self.head = true;
        found
    }

    /// Whether `value`, a declarator's initial value, is a closure that dies with its iteration.
    fn dies_with_iteration(&self, value: &Expression<'_>) -> bool {
        let Some(call_only) = self.call_only else {
            return false;
        };
        // Its body makes no closure (nor evaluates code that could): visited as a loop's whole
        // head, any closure inside it counts.
        let mut inner = IterationClosureFinder::new(None);
        let captured = match value.without_parentheses() {
            Expression::FunctionExpression(function) if call_only.contains(function.span.start) => {
                ast_visit::visit_formal_parameters(&mut inner, &function.params)
                    || function
                        .body
                        .as_ref()
                        .is_some_and(|body| ast_visit::visit_function_body(&mut inner, body))
            }
            Expression::ArrowFunctionExpression(arrow) if call_only.contains(arrow.span.start) => {
                ast_visit::visit_formal_parameters(&mut inner, &arrow.params)
                    || ast_visit::visit_arrow_function_body(&mut inner, &arrow.body)
            }
            _ => return false,
        };
        !captured
    }
}

impl<'a> AstVisitor<'a> for IterationClosureFinder<'_> {
    fn interests(&self) -> AstInterests {
        AstInterests::visit(&[AstKind::VariableDeclaration, AstKind::CallExpression])
            .with_stop(AstMask::NESTED_SCOPES)
    }

    fn visit_variable_declaration(
        &mut self,
        it: &oxc_ast::ast::VariableDeclaration<'a>,
    ) -> WalkControl {
        let lexical = matches!(
            it.kind,
            VariableDeclarationKind::Let | VariableDeclarationKind::Const
        );
        for declarator in &it.declarations {
            let plain = matches!(
                declarator.id,
                oxc_ast::ast::BindingPattern::BindingIdentifier(_)
            );
            match &declarator.init {
                Some(init) if !self.head && lexical && plain && self.dies_with_iteration(init) => {}
                _ => {
                    if ast_visit::visit_variable_declarator(self, declarator) {
                        return WalkControl::Stop;
                    }
                }
            }
        }
        WalkControl::Skip
    }

    fn visit_call_expression(&mut self, call: &oxc_ast::ast::CallExpression<'a>) -> WalkControl {
        WalkControl::stop_if(super::super::early::is_direct_eval_call(call))
    }
}

pub(super) fn iteration_may_capture_bindings(
    left: &ForStatementLeft<'_>,
    right: &Expression<'_>,
    body: &Statement<'_>,
    call_only: Option<&StartSet>,
) -> bool {
    let mut finder = IterationClosureFinder::new(call_only);
    (match left {
        ForStatementLeft::VariableDeclaration(declaration) => {
            ast_visit::visit_variable_declaration(&mut finder, declaration)
        }
        _ => false,
    }) || ast_visit::visit_expression(&mut finder, right)
        || finder.body(body)
}

/// Whether a `for (let ...; test; update) body` loop may make a closure that outlives the
/// iteration it captured (`IterationClosureFinder`).
pub(in crate::compile::ast) fn for_loop_may_capture_bindings(
    item: &ForStatement<'_>,
    call_only: Option<&StartSet>,
) -> bool {
    let mut finder = IterationClosureFinder::new(call_only);
    item.init
        .as_ref()
        .is_some_and(|init| ast_visit::visit_for_statement_init(&mut finder, init))
        || item
            .test
            .as_ref()
            .is_some_and(|test| ast_visit::visit_expression(&mut finder, test))
        || item
            .update
            .as_ref()
            .is_some_and(|update| ast_visit::visit_expression(&mut finder, update))
        || finder.body(&item.body)
}
