//! Possible constructor identities through lexical bindings. These are source
//! obligations, never replacements for runtime callee identity or source guards.

use super::{DynamicFunctionKind as Kind, NativeSourceKey};
use crate::compile::ast_visit::{self, AstInterests, AstKind, AstVisitor, WalkControl};
use oxc_ast::ast::*;
use oxc_semantic::{Scoping, SymbolId};
use std::collections::{BTreeMap, BTreeSet};

/// The kinds in a set: one bit per position in `Kind::ALL`.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Kinds(u64);
const _: () = assert!(Kind::ALL.len() <= u64::BITS as usize);
impl Kinds {
    fn bit(kind: Kind) -> u64 {
        let position = Kind::ALL
            .iter()
            .position(|candidate| *candidate == kind)
            .expect("every kind is listed in ALL");
        1 << position
    }
    fn one(kind: Kind) -> Self {
        Self(Self::bit(kind))
    }
    fn merge(&mut self, other: Self) {
        self.0 |= other.0;
    }
    fn iter(self) -> impl Iterator<Item = Kind> {
        Kind::ALL
            .into_iter()
            .filter(move |&kind| self.0 & Self::bit(kind) != 0)
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Flow {
    callable: Kinds,
    elements: Kinds,
}
impl Flow {
    fn merge(&mut self, other: Self) -> bool {
        let before = *self;
        self.callable.merge(other.callable);
        self.elements.merge(other.elements);
        *self != before
    }
}

enum Term {
    Constructor(Kind),
    Binding(SymbolId),
    Union(Vec<Self>),
    Array(Vec<Self>),
    Iterated(Box<Self>),
}
impl Term {
    fn union(terms: impl IntoIterator<Item = Self>) -> Option<Self> {
        let mut terms = terms.into_iter();
        let first = terms.next()?;
        let Some(second) = terms.next() else {
            return Some(first);
        };
        Some(Self::Union(
            std::iter::once(first)
                .chain(std::iter::once(second))
                .chain(terms)
                .collect(),
        ))
    }
    fn value(&self, bindings: &BTreeMap<SymbolId, Flow>) -> Flow {
        match self {
            Self::Constructor(kind) => Flow {
                callable: Kinds::one(*kind),
                ..Default::default()
            },
            Self::Binding(symbol) => bindings.get(symbol).copied().unwrap_or_default(),
            Self::Union(terms) => terms.iter().fold(Flow::default(), |mut value, term| {
                value.merge(term.value(bindings));
                value
            }),
            Self::Array(terms) => Flow {
                elements: terms.iter().fold(Kinds::default(), |mut kinds, term| {
                    kinds.merge(term.value(bindings).callable);
                    kinds
                }),
                ..Default::default()
            },
            Self::Iterated(term) => Flow {
                callable: term.value(bindings).elements,
                ..Default::default()
            },
        }
    }
    fn dependencies(&self, symbols: &mut BTreeSet<SymbolId>) {
        match self {
            Self::Binding(symbol) => {
                symbols.insert(*symbol);
            }
            Self::Union(terms) | Self::Array(terms) => {
                for term in terms {
                    term.dependencies(symbols);
                }
            }
            Self::Iterated(term) => term.dependencies(symbols),
            Self::Constructor(_) => {}
        }
    }
}

struct Constraint {
    binding: SymbolId,
    value: Term,
}
struct Request {
    callee: Term,
    source: Option<(String, String)>,
    offset: u32,
}
struct Discovery<'s> {
    scoping: &'s Scoping,
    constraints: Vec<Constraint>,
    requests: Vec<Request>,
}
/// The constructor term of `object.constructor` for a function or arrow literal `object`, by its
/// kind; `None` for any other object.
fn constructor_term(object: &Expression<'_>) -> Option<Term> {
    let kind = match object {
        Expression::FunctionExpression(function) => match (function.r#async, function.generator) {
            (false, false) => Kind::Ordinary,
            (true, false) => Kind::Async,
            (false, true) => Kind::Generator,
            (true, true) => Kind::AsyncGenerator,
        },
        Expression::ArrowFunctionExpression(function) => {
            if function.r#async {
                Kind::Async
            } else {
                Kind::Ordinary
            }
        }
        _ => return None,
    };
    Some(Term::Constructor(kind))
}

impl Discovery<'_> {
    fn symbol(&self, name: &IdentifierReference<'_>) -> Option<SymbolId> {
        self.scoping
            .get_reference(name.reference_id.get()?)
            .symbol_id()
    }
    fn expression(&self, expression: &Expression<'_>) -> Option<Term> {
        match expression.get_inner_expression() {
            Expression::Identifier(name) => self.identifier_term(name),
            Expression::StaticMemberExpression(member)
                if member.property.name == "Function"
                    && matches!(member.object.get_inner_expression(), Expression::Identifier(name) if name.name == "globalThis") =>
            {
                Some(Term::Constructor(Kind::Ordinary))
            }
            Expression::StaticMemberExpression(member) if member.property.name == "constructor" => {
                constructor_term(member.object.get_inner_expression())
            }
            Expression::ArrayExpression(array) => self.array_term(array),
            Expression::ConditionalExpression(branch) => Term::union(
                [&branch.consequent, &branch.alternate]
                    .into_iter()
                    .filter_map(|value| self.expression(value)),
            ),
            Expression::LogicalExpression(branch) => Term::union(
                [&branch.left, &branch.right]
                    .into_iter()
                    .filter_map(|value| self.expression(value)),
            ),
            Expression::AssignmentExpression(assignment)
                if assignment.operator == AssignmentOperator::Assign =>
            {
                self.expression(&assignment.right)
            }
            Expression::SequenceExpression(sequence) => {
                self.expression(sequence.expressions.last()?)
            }
            _ => None,
        }
    }

    /// The term of an identifier: its binding, and for `Function` also the ordinary constructor
    /// of the global `Function`.
    fn identifier_term(&self, name: &IdentifierReference<'_>) -> Option<Term> {
        let alias = self.symbol(name).map(Term::Binding);
        if name.name == "Function" {
            Term::union(std::iter::once(Term::Constructor(Kind::Ordinary)).chain(alias))
        } else {
            alias
        }
    }

    /// The term of an array literal: its elements' terms, a spread element's values iterated;
    /// `None` for an empty array.
    fn array_term(&self, array: &ArrayExpression<'_>) -> Option<Term> {
        let terms: Vec<_> = array
            .elements
            .iter()
            .filter_map(|element| match element {
                ArrayExpressionElement::SpreadElement(spread) => self
                    .expression(&spread.argument)
                    .map(|value| Term::Iterated(Box::new(value))),
                _ => element
                    .as_expression()
                    .and_then(|value| self.expression(value)),
            })
            .collect();
        (!terms.is_empty()).then_some(Term::Array(terms))
    }

    fn request(&mut self, callee: &Expression<'_>, arguments: &[Argument<'_>], offset: u32) {
        let Some(callee) = self.expression(callee) else {
            return;
        };
        let strings = arguments
            .iter()
            .map(
                |argument| match argument.as_expression()?.get_inner_expression() {
                    Expression::StringLiteral(text) => Some(text.value.as_str()),
                    _ => None,
                },
            )
            .collect::<Option<Vec<_>>>();
        let source = strings.map(|mut strings| {
            let body = strings.pop().unwrap_or_default().to_owned();
            (strings.join(","), body)
        });
        self.requests.push(Request {
            callee,
            source,
            offset,
        });
    }
    /// Each binding's flow: the join of every constraint's value over the bindings it reads, solved by the
    /// one fixpoint driver (`dataflow::solve`) with each constraint a block.
    fn solve(&self) -> BTreeMap<SymbolId, Flow> {
        let mut problem = Constraints::of(&self.constraints);
        let inputs = crate::dataflow::solve(&mut problem);
        let mut bindings = BTreeMap::new();
        for (constraint, input) in self.constraints.iter().zip(inputs) {
            if let Some(input) = input {
                crate::dataflow::Dataflow::join(
                    &problem,
                    &mut bindings,
                    &constraint.output(&input),
                );
            }
        }
        bindings
    }
}

impl Constraint {
    /// The flow this constraint gives its binding, from the flows of the bindings it reads.
    fn output(&self, input: &BTreeMap<SymbolId, Flow>) -> BTreeMap<SymbolId, Flow> {
        let value = self.value.value(input);
        if value == Flow::default() {
            BTreeMap::new()
        } else {
            BTreeMap::from([(self.binding, value)])
        }
    }
}

/// The constraints as a dataflow problem: a constraint's output (its binding's flow) reaches every
/// constraint whose value reads that binding.
struct Constraints<'c> {
    constraints: &'c [Constraint],
    dependents: Vec<Vec<usize>>,
}
impl<'c> Constraints<'c> {
    fn of(constraints: &'c [Constraint]) -> Self {
        let mut readers: BTreeMap<SymbolId, Vec<usize>> = BTreeMap::new();
        for (index, constraint) in constraints.iter().enumerate() {
            let mut dependencies = BTreeSet::new();
            constraint.value.dependencies(&mut dependencies);
            for dependency in dependencies {
                readers.entry(dependency).or_default().push(index);
            }
        }
        let dependents = constraints
            .iter()
            .map(|constraint| {
                readers
                    .get(&constraint.binding)
                    .cloned()
                    .unwrap_or_default()
            })
            .collect();
        Self {
            constraints,
            dependents,
        }
    }
}
impl crate::dataflow::Dataflow for Constraints<'_> {
    type State = BTreeMap<SymbolId, Flow>;
    fn blocks(&self) -> usize {
        self.constraints.len()
    }
    fn edges(&self, block: usize) -> &[usize] {
        &self.dependents[block]
    }
    fn entry_state(&self, _block: usize) -> Option<Self::State> {
        Some(BTreeMap::new())
    }
    fn join(&self, into: &mut Self::State, incoming: &Self::State) -> bool {
        incoming.iter().fold(false, |changed, (&binding, &flow)| {
            into.entry(binding).or_default().merge(flow) | changed
        })
    }
    fn transfer(&mut self, block: usize, state: &Self::State) -> Self::State {
        self.constraints[block].output(state)
    }
}

impl<'a> AstVisitor<'a> for Discovery<'_> {
    fn interests(&self) -> AstInterests {
        AstInterests::visit(&[
            AstKind::VariableDeclarator,
            AstKind::AssignmentExpression,
            AstKind::ForOfStatement,
            AstKind::CallExpression,
            AstKind::NewExpression,
        ])
    }

    fn visit_variable_declarator(&mut self, declaration: &VariableDeclarator<'a>) -> WalkControl {
        if let BindingPattern::BindingIdentifier(name) = &declaration.id
            && let Some(binding) = name.symbol_id.get()
            && let Some(value) = declaration
                .init
                .as_ref()
                .and_then(|value| self.expression(value))
        {
            self.constraints.push(Constraint { binding, value });
        }
        WalkControl::Continue
    }

    fn visit_assignment_expression(
        &mut self,
        assignment: &AssignmentExpression<'a>,
    ) -> WalkControl {
        if assignment.operator == AssignmentOperator::Assign
            && let AssignmentTarget::AssignmentTargetIdentifier(name) = &assignment.left
            && let Some(binding) = self.symbol(name)
            && let Some(value) = self.expression(&assignment.right)
        {
            self.constraints.push(Constraint { binding, value });
        }
        WalkControl::Continue
    }

    fn visit_for_of_statement(&mut self, statement: &ForOfStatement<'a>) -> WalkControl {
        let binding = match &statement.left {
            ForStatementLeft::VariableDeclaration(declaration) => {
                match declaration.declarations.as_slice() {
                    [declaration] => match &declaration.id {
                        BindingPattern::BindingIdentifier(name) => name.symbol_id.get(),
                        _ => None,
                    },
                    _ => None,
                }
            }
            ForStatementLeft::AssignmentTargetIdentifier(name) => self.symbol(name),
            _ => None,
        };
        if let Some(binding) = binding
            && let Some(value) = self.expression(&statement.right)
        {
            self.constraints.push(Constraint {
                binding,
                value: Term::Iterated(Box::new(value)),
            });
        }
        WalkControl::Continue
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) -> WalkControl {
        self.request(&call.callee, &call.arguments, call.span.start);
        WalkControl::Continue
    }

    fn visit_new_expression(&mut self, call: &NewExpression<'a>) -> WalkControl {
        self.request(&call.callee, &call.arguments, call.span.start);
        WalkControl::Continue
    }
}

pub(super) fn analyze(
    program: &Program<'_>,
    scoping: &Scoping,
    specialized: bool,
) -> (Vec<NativeSourceKey>, Vec<u32>) {
    let mut discovery = Discovery {
        scoping,
        constraints: Vec::new(),
        requests: Vec::new(),
    };
    ast_visit::visit_program(&mut discovery, program);
    let bindings = discovery.solve();
    let mut sources = BTreeSet::new();
    let mut dynamic = BTreeSet::new();
    for request in discovery.requests {
        for kind in request.callee.value(&bindings).callable.iter() {
            match &request.source {
                Some((parameters, body)) => {
                    sources.insert(NativeSourceKey::function_constructor(
                        specialized,
                        kind,
                        parameters,
                        body,
                    ));
                }
                None => {
                    dynamic.insert(request.offset);
                }
            }
        }
    }
    (sources.into_iter().collect(), dynamic.into_iter().collect())
}
