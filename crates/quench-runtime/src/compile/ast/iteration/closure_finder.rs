//! Loops: whether a loop's closures may outlive the iteration that captured its bindings.

use super::*;
use oxc_ast_visit::{Visit, walk};
use oxc_syntax::scope::ScopeFlags;

/// Finds whether a loop may make a closure that outlives the iteration it captured, so the
/// loop's bindings need a copy of the environment per iteration (`CloneEnv`). A closure that is
/// the initial value of a `let` or `const` declared in the loop's body, whose binding is only
/// ever called (`Function::prototype_unobservable`), and that makes no closure itself, dies with
/// its iteration in strict code: the binding is the value's only home and is out of scope at the
/// next iteration, and no legacy `caller` hands it out. It reads the iteration's bindings while
/// they are current, so it needs no copy.
struct IterationClosureFinder<'s> {
    found: bool,
    /// The closures that may die with their iteration (`Compiler::prototype_unobservable`),
    /// none in sloppy code.
    call_only: Option<&'s FxHashSet<u32>>,
    /// Inside the loop's head, whose bindings each iteration copies: any closure there counts.
    head: bool,
}

impl<'s> IterationClosureFinder<'s> {
    fn new(call_only: Option<&'s FxHashSet<u32>>) -> Self {
        Self {
            found: false,
            call_only,
            head: true,
        }
    }

    fn body(&mut self, body: &Statement<'_>) {
        self.head = false;
        self.visit_statement(body);
        self.head = true;
    }

    /// Whether `value`, a declarator's initial value, is a closure that dies with its iteration.
    fn dies_with_iteration(&self, value: &Expression<'_>) -> bool {
        let Some(call_only) = self.call_only else {
            return false;
        };
        // Its body makes no closure (nor evaluates code that could): visited as a loop's whole
        // head, any closure inside it counts.
        let mut inner = IterationClosureFinder::new(None);
        match value.without_parentheses() {
            Expression::FunctionExpression(function)
                if call_only.contains(&function.span.start) =>
            {
                inner.visit_formal_parameters(&function.params);
                if let Some(body) = &function.body {
                    inner.visit_function_body(body);
                }
            }
            Expression::ArrowFunctionExpression(arrow) if call_only.contains(&arrow.span.start) => {
                inner.visit_formal_parameters(&arrow.params);
                inner.visit_arrow_function_body(&arrow.body);
            }
            _ => return false,
        }
        !inner.found
    }
}

impl<'a> Visit<'a> for IterationClosureFinder<'_> {
    fn visit_function(&mut self, _: &oxc_ast::ast::Function<'a>, _: ScopeFlags) {
        self.found = true;
    }

    fn visit_arrow_function_expression(&mut self, _: &oxc_ast::ast::ArrowFunctionExpression<'a>) {
        self.found = true;
    }

    fn visit_class(&mut self, _: &oxc_ast::ast::Class<'a>) {
        self.found = true;
    }

    fn visit_variable_declaration(&mut self, it: &oxc_ast::ast::VariableDeclaration<'a>) {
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
                _ => self.visit_variable_declarator(declarator),
            }
        }
    }

    fn visit_call_expression(&mut self, call: &oxc_ast::ast::CallExpression<'a>) {
        if super::super::early::is_direct_eval_call(call) {
            self.found = true;
        } else {
            walk::walk_call_expression(self, call);
        }
    }
}

pub(super) fn iteration_may_capture_bindings(
    left: &ForStatementLeft<'_>,
    right: &Expression<'_>,
    body: &Statement<'_>,
    call_only: Option<&FxHashSet<u32>>,
) -> bool {
    let mut finder = IterationClosureFinder::new(call_only);
    if let ForStatementLeft::VariableDeclaration(declaration) = left {
        finder.visit_variable_declaration(declaration);
    }
    finder.visit_expression(right);
    finder.body(body);
    finder.found
}

/// Whether a `for (let ...; test; update) body` loop may make a closure that outlives the
/// iteration it captured (`IterationClosureFinder`).
pub(in crate::compile::ast) fn for_loop_may_capture_bindings(
    item: &ForStatement<'_>,
    call_only: Option<&FxHashSet<u32>>,
) -> bool {
    let mut finder = IterationClosureFinder::new(call_only);
    if let Some(init) = &item.init {
        finder.visit_for_statement_init(init);
    }
    if let Some(test) = &item.test {
        finder.visit_expression(test);
    }
    if let Some(update) = &item.update {
        finder.visit_expression(update);
    }
    finder.body(&item.body);
    finder.found
}
