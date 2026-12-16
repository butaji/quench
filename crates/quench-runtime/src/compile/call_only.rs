//! Function expressions whose own `prototype` no program text can observe.
//!
//! An ordinary function expression gets a fresh `prototype` object when it is evaluated.
//! A program reads that object only through the function value. Take a function
//! expression stored only into a local binding by a plain `=` whose value goes nowhere,
//! where the binding is read only as a callee (`f(...)`) and never otherwise read, aliased
//! or rebound: it reaches no other value, since a call of it binds `this` from its
//! receiver, not the function itself. Its own body cannot name it either: it is anonymous
//! and reads no `arguments` object, whose `callee` would. The one other way to reach it is a
//! callee's legacy `caller`, which makes the `prototype` first (`Vm::function_caller_value`).
//! A direct `eval` can read any binding of the scopes around it, so their bindings make no
//! claim. A `with` object can only redirect a name the analysis classified by its syntax,
//! which hands the binding's value nowhere new.

pub(in crate::compile) mod deferred;
pub(super) use deferred::{compiles_at_load, invoked_where_made};

use crate::compile::StartSet;
use crate::compile::ast_visit::{self, AstInterests, AstKind, AstVisitor, WalkControl};
use oxc_ast::ast::{
    ArrowFunctionExpression, AssignmentExpression, AssignmentOperator, AssignmentTarget,
    CallExpression, Expression, ExpressionStatement, Function, IdentifierReference,
    SequenceExpression, VariableDeclarator,
};
use oxc_semantic::{ReferenceId, Scoping, Semantic, SymbolId};
use oxc_span::Span;
use oxc_syntax::scope::{ScopeFlags, ScopeId};
use rustc_hash::{FxHashMap, FxHashSet};

/// How one identifier reference uses its binding.
#[derive(Clone, Copy)]
enum Use {
    /// The whole callee of a call.
    Callee,
    /// The target of a discarded `=` of the function expression starting there.
    StoresFunction(u32),
    /// Anything else, which may let the value go anywhere.
    Other,
}

/// What a `var`, `let` or `const` declarator binds its name to first.
enum Initial {
    Nothing,
    Function(u32),
    Other,
}

/// The scopes a direct `eval` reads: each one that holds a direct `eval`, and the scopes around it.
fn direct_eval_scopes(scoping: &Scoping) -> FxHashSet<ScopeId> {
    scoping
        .scope_descendants_from_root()
        .filter(|scope| scoping.scope_flags(*scope).contains(ScopeFlags::DirectEval))
        .flat_map(|scope| scoping.scope_ancestors(scope))
        .collect()
}

/// The source starts of the function expressions whose `prototype` is unobservable.
pub(super) fn prototype_unobservable_functions<'a>(
    semantic: &Semantic<'a>,
    program: &oxc_ast::ast::Program<'a>,
    reached: &FxHashSet<Box<str>>,
) -> StartSet {
    let scoping = semantic.scoping();
    let evaluated = direct_eval_scopes(scoping);
    let mut uses = References::default();
    ast_visit::visit_program(&mut uses, program);
    uses.finish();
    let root = scoping.root_scope_id();
    let mut found = StartSet::default();
    for (symbol, initial) in &uses.declarators {
        let scope = scoping.symbol_scope_id(*symbol);
        if scope == root
            || evaluated.contains(&scope)
            || !scoping.symbol_redeclarations(*symbol).is_empty()
            || reached.contains(scoping.symbol_name(*symbol))
        {
            continue;
        }
        let mut stored = match initial {
            Initial::Nothing => Vec::new(),
            Initial::Function(start) => vec![*start],
            Initial::Other => continue,
        };
        if only_called(scoping, &uses, *symbol, &mut stored) {
            found.extend(
                stored
                    .into_iter()
                    .filter(|start| uses.plain_functions.contains(*start as usize)),
            );
        }
    }
    found
}

/// Whether every reference to `symbol` is a call of it or a discarded store of a function
/// expression, whose start `stored` collects for each such store.
fn only_called(
    scoping: &Scoping,
    uses: &References,
    symbol: SymbolId,
    stored: &mut Vec<u32>,
) -> bool {
    scoping
        .get_resolved_reference_ids(symbol)
        .iter()
        .all(|reference| match uses.references.get(reference) {
            Some(Use::Callee) => true,
            Some(Use::StoresFunction(start)) => {
                stored.push(*start);
                true
            }
            Some(Use::Other) | None => false,
        })
}

/// One walk of the program: each identifier reference's use, each simple declarator's
/// first value, and the anonymous ordinary function expressions that read no `arguments`.
#[derive(Default)]
struct References {
    references: FxHashMap<ReferenceId, Use>,
    declarators: Vec<(SymbolId, Initial)>,
    plain_functions: crate::bitset::BitSet,
    /// Every `arguments` read, whichever function's object it names.
    arguments_reads: Vec<Span>,
    /// The function expressions seen so far, checked against `arguments_reads` at the end.
    functions: Vec<Span>,
    /// The non-async arrows, plain whatever they read (`visit_arrow_function_expression`).
    plain_arrows: crate::bitset::BitSet,
}

/// The source start of `value` where it is a function expression or an arrow: the closures a
/// binding may hold as its only value (`Initial::Function`, `Use::StoresFunction`).
fn function_start(value: &Expression<'_>) -> Option<u32> {
    match value.without_parentheses() {
        Expression::FunctionExpression(function) => Some(function.span.start),
        Expression::ArrowFunctionExpression(arrow) => Some(arrow.span.start),
        _ => None,
    }
}

impl References {
    fn mark(&mut self, reference: &IdentifierReference<'_>, usage: Use) {
        if let Some(id) = reference.reference_id.get() {
            self.references.entry(id).or_insert(usage);
        }
    }

    /// A value the program discards: a `=` of a function expression to a binding there
    /// stores it and nothing else.
    fn discarded(&mut self, expression: &Expression<'_>) {
        if let Expression::AssignmentExpression(assignment) = expression.without_parentheses() {
            self.discarded_assignment(assignment);
        }
    }

    fn discarded_assignment(&mut self, assignment: &AssignmentExpression<'_>) {
        if assignment.operator == AssignmentOperator::Assign
            && let AssignmentTarget::AssignmentTargetIdentifier(target) = &assignment.left
            && let Some(start) = function_start(&assignment.right)
        {
            self.mark(target, Use::StoresFunction(start));
        }
    }

    fn finish(&mut self) {
        let reads = std::mem::take(&mut self.arguments_reads);
        for function in std::mem::take(&mut self.functions) {
            if !reads
                .iter()
                .any(|read| function.start <= read.start && read.end <= function.end)
            {
                self.plain_functions.insert_growing(function.start as usize);
            }
        }
        let arrows = std::mem::take(&mut self.plain_arrows);
        for arrow in arrows.iter() {
            self.plain_functions.insert_growing(arrow);
        }
    }
}

impl<'a> AstVisitor<'a> for References {
    fn interests(&self) -> AstInterests {
        AstInterests::visit(&[
            AstKind::IdentifierReference,
            AstKind::CallExpression,
            AstKind::ExpressionStatement,
            AstKind::SequenceExpression,
            AstKind::VariableDeclarator,
            AstKind::ArrowFunctionExpression,
            AstKind::Function,
        ])
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) -> WalkControl {
        if it.name == "arguments" {
            self.arguments_reads.push(it.span);
        }
        self.mark(it, Use::Other);
        WalkControl::Continue
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) -> WalkControl {
        if let Expression::Identifier(callee) = &it.callee {
            self.mark(callee, Use::Callee);
        }
        WalkControl::Continue
    }

    fn visit_expression_statement(&mut self, it: &ExpressionStatement<'a>) -> WalkControl {
        self.discarded(&it.expression);
        WalkControl::Continue
    }

    fn visit_sequence_expression(&mut self, it: &SequenceExpression<'a>) -> WalkControl {
        if let Some((_, discarded)) = it.expressions.split_last() {
            for expression in discarded {
                self.discarded(expression);
            }
        }
        WalkControl::Continue
    }

    fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'a>) -> WalkControl {
        if let oxc_ast::ast::BindingPattern::BindingIdentifier(binding) = &it.id
            && let Some(symbol) = binding.symbol_id.get()
        {
            let initial = match it.init.as_ref().map(Expression::without_parentheses) {
                None => Initial::Nothing,
                Some(value) => function_start(value).map_or(Initial::Other, Initial::Function),
            };
            self.declarators.push((symbol, initial));
        }
        WalkControl::Continue
    }

    fn visit_arrow_function_expression(
        &mut self,
        it: &ArrowFunctionExpression<'a>,
    ) -> WalkControl {
        // An arrow has no `prototype`, no own `arguments` (a read names its maker's) and no name
        // its body could read it by: stored only into a binding read only as a callee, its value
        // goes nowhere else. Its `this` is its maker's, read through the environment either way.
        if !it.r#async {
            self.plain_arrows.insert_growing(it.span.start as usize);
        }
        WalkControl::Continue
    }

    fn visit_function(&mut self, it: &Function<'a>, _flags: ScopeFlags) -> WalkControl {
        if it.is_expression() && it.id.is_none() && !it.r#async && !it.generator {
            self.functions.push(it.span);
        }
        WalkControl::Continue
    }
}
