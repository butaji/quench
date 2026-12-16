//! Function bodies parsed lazily (TOD-929). The parser releases the arena of each
//! outermost plain function body and keeps it as its directives
//! (`ParseOptions::lazy_function_bodies`); the compiler parses each again, alone, at the
//! point it compiles that function, so the whole program's tree never exists at once.
//!
//! A kept body stands in for the one released with a direct `eval()` call, which every
//! analysis of the code around a function already reads as "may reference and assign any
//! visible binding": what that code concludes about the body is what it would conclude
//! for any body. The function itself compiles from its real body. A body that fails an
//! early check alone makes the compilation fail, and the program compiles again eagerly,
//! so its diagnostics are the eager ones.
mod facts;
pub(super) use facts::{BodyFacts, parse_collecting, parse_free_names};
mod arrow;
pub(super) use arrow::is_released_arrow;
mod method;
pub(super) use method::{MethodPlace, is_released_method};
mod reparse;
use crate::compile::StartSet;
use oxc_allocator::Allocator;
pub(super) use reparse::{Nesting, ReparseFailure, parse_chunk, reparse};
mod parse_arena;
use oxc_ast::ast::{
    Argument, CallExpression, Expression, ExpressionStatement, Function, FunctionBody,
    IdentifierReference, Program, Statement,
};
use crate::compile::ast_visit::{
    self, AstInterests, AstKind, AstVisitor, WalkControl, mut_visit,
};
use oxc_span::SourceType;
pub(crate) use parse_arena::sized_arena;
pub(super) use parse_arena::{arena, release_after, release_parsed_free_pages};
pub(crate) use parse_arena::{expire_warm_arena, release_warm_arena};
/// The starts of the functions compiled from their bodies parsed again, sorted.
pub(super) fn sorted(mut starts: Vec<u32>) -> Box<[u32]> {
    starts.sort_unstable();
    starts.dedup();
    starts.into_boxed_slice()
}

/// The name a stand-in body calls (see the module documentation).
const STAND_IN_CALLEE: &str = "eval";

/// `source` parsed as a compilation parses it, with the bodies of functions starting at or
/// after `lazy_from` parsed lazily when set, each skimmed by `skim` or else checked by `check`
/// before it is released.
pub(super) fn parse<'a>(
    allocator: &'a Allocator,
    source: &'a str,
    source_type: SourceType,
    lazy_from: Option<u32>,
    check: Option<oxc_parser::LazyBodyCheck>,
    skim: Option<oxc_parser::LazyBodySkim>,
    inherited_strict: bool,
    nested: bool,
    recognize: super::annex_b_targets::Recognize,
    skip: Option<oxc_parser::LazyBodySkip>,
    declared: Option<&mut crate::bytecode::DeclaredTypes>,
) -> oxc_parser::ParserReturn<'a> {
    let mut parsed = super::annex_b_targets::parse_program_with(
        allocator,
        source,
        source_type,
        lazy_from,
        check,
        skim,
        inherited_strict,
        nested,
        recognize,
        skip,
        declared,
    );
    if !parsed.lazy_function_bodies.is_empty() {
        let starts: StartSet = parsed.lazy_function_bodies.iter().copied().collect();
        stand_in(allocator, &mut parsed.program, &starts);
    }
    parsed
}

/// Replaces the statements of each function body of `program` starting at one of `starts`
/// with the stand-in (see the module documentation).
pub(super) fn stand_in<'a>(allocator: &'a Allocator, program: &mut Program<'a>, starts: &StartSet) {
    mut_visit::visit_program(&mut StandIns { allocator, starts }, program);
}

/// Whether `body` is a released body's stand-in (`stand_in`): one statement, empty and at the
/// body's start, which no source text parses to.
pub(super) fn is_stand_in(body: &FunctionBody<'_>) -> bool {
    matches!(body.statements.as_slice(), [Statement::ExpressionStatement(statement)]
        if statement.span.is_empty() && statement.span.start == body.span.start)
}

/// Gives each lazily parsed body its stand-in.
struct StandIns<'s, 'a> {
    allocator: &'a Allocator,
    starts: &'s StartSet,
}

impl<'a> mut_visit::AstMutVisitor<'a> for StandIns<'_, 'a> {
    fn mask(&self) -> mut_visit::MutMask {
        mut_visit::MutMask::of(&[mut_visit::MutKind::FunctionBody])
    }

    fn visit_function_body(
        &mut self,
        body: &mut FunctionBody<'a>,
    ) -> crate::compile::ast_visit::WalkControl {
        if self.starts.contains(body.span.start) {
            let builder = oxc_ast::builder::AstBuilder::new(self.allocator);
            let span = oxc_span::Span::empty(body.span.start);
            let callee =
                Expression::Identifier(IdentifierReference::boxed(span, STAND_IN_CALLEE, &builder));
            let call = CallExpression::boxed(
                span,
                callee,
                None,
                oxc_allocator::Vec::<Argument<'a>>::new_in(&self.allocator),
                false,
                &builder,
            );
            let statement =
                ExpressionStatement::boxed(span, Expression::CallExpression(call), &builder);
            body.statements.clear();
            body.statements
                .push(Statement::ExpressionStatement(statement));
            return crate::compile::ast_visit::WalkControl::Skip;
        }
        crate::compile::ast_visit::WalkControl::Continue
    }
}

/// A function's source wrapped to parse alone in its context: `wrapper` gives it the
/// syntactic form it had, and a directive the strictness it inherits where the goal does
/// not imply it. `doc` is the JSDoc comment that types the function from outside its text
/// (`DeclaredTypes::leading_doc`), put back before it so the body parses to the tree its load
/// annotated. Returns the text and the offset of the function's source in it.
pub(super) fn text_alone(
    (doc, snippet): (&str, &str),
    (prefix, suffix): (&str, &str),
    inherited_strict: bool,
    source_type: SourceType,
) -> (String, u32) {
    let strict = if inherited_strict && !source_type.is_module() {
        "\"use strict\";"
    } else {
        ""
    };
    let gap = if doc.is_empty() { "" } else { " " };
    let text = format!("{strict}{prefix}{doc}{gap}{snippet}{suffix}");
    (
        text,
        (strict.len() + prefix.len() + doc.len() + gap.len()) as u32,
    )
}

/// The wrapper of a plain function parsed alone: an expression parses parenthesized.
fn plain_wrapper(expression: bool) -> (&'static str, &'static str) {
    if expression { ("(", ")") } else { ("", "") }
}

/// Whether `source` parses as `source_type` with no syntax error OXC reports, parsing and
/// checking the bodies of its functions one at a time: a lazily parsed body is checked as
/// its source parsed alone, which reports every error the whole program reports inside it
/// (TOD-929 stage 1), so the whole program's tree never exists at once. A body can fail
/// alone and not in its program (a private name of an enclosing class), so a failure inside
/// one is settled by checking the whole program.
pub(crate) fn syntax_valid(source: &str, source_type: SourceType) -> bool {
    match syntax_verdict(source, source_type, 0) {
        Verdict::Valid => true,
        Verdict::Invalid => false,
        Verdict::BodyFailed => syntax_valid_whole(source, source_type),
    }
}

/// The whole program's tree checked at once.
fn syntax_valid_whole(source: &str, source_type: SourceType) -> bool {
    let allocator = arena(source);
    let parsed = oxc_parser::Parser::new(&allocator, source, source_type).parse();
    parsed.diagnostics.is_empty()
        && oxc_semantic::SemanticBuilder::new()
            .with_check_syntax_error(true)
            .build(&parsed.program)
            .diagnostics
            .is_empty()
}

/// What a lazily parsed check of a text found.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Verdict {
    Valid,
    /// The code outside its lazily parsed bodies has an error, which the whole text has too.
    Invalid,
    /// A body parsed alone has an error, which the whole text may not.
    BodyFailed,
}

fn syntax_verdict(text: &str, source_type: SourceType, lazy_from: u32) -> Verdict {
    let allocator = arena(text);
    let parsed = oxc_parser::Parser::new(&allocator, text, source_type)
        .with_options(oxc_parser::ParseOptions {
            lazy_function_bodies: Some(lazy_from),
            ..oxc_parser::ParseOptions::default()
        })
        .parse();
    if !parsed.diagnostics.is_empty()
        || !oxc_semantic::SemanticBuilder::new()
            .with_check_syntax_error(true)
            .build(&parsed.program)
            .diagnostics
            .is_empty()
    {
        return Verdict::Invalid;
    }
    if parsed.lazy_function_bodies.is_empty() {
        return Verdict::Valid;
    }
    let mut lazy = LazyFunctions {
        starts: parsed.lazy_function_bodies.iter().copied().collect(),
        strict: source_type.is_module() || has_use_strict(&parsed.program.directives),
        found: Vec::new(),
    };
    ast_visit::visit_program(&mut lazy, &parsed.program);
    let found = lazy.found;
    drop(parsed);
    drop(allocator);
    if found
        .into_iter()
        .all(|function| lazy_body_valid(text, source_type, function))
    {
        Verdict::Valid
    } else {
        Verdict::BodyFailed
    }
}

/// Whether one lazily parsed function body is valid, parsed alone inside its wrapper.
fn lazy_body_valid(text: &str, source_type: SourceType, function: LazyFunction) -> bool {
    let snippet = &text[function.start as usize..function.end as usize];
    let (alone, offset) = text_alone(
        ("", snippet),
        plain_wrapper(function.expression),
        function.inherited_strict,
        source_type,
    );
    syntax_verdict(&alone, source_type, offset + 1) == Verdict::Valid
}

fn has_use_strict(directives: &[oxc_ast::ast::Directive<'_>]) -> bool {
    directives
        .iter()
        .any(|directive| directive.directive == "use strict")
}

/// A function whose body was parsed lazily, as it parses alone.
struct LazyFunction {
    start: u32,
    end: u32,
    expression: bool,
    inherited_strict: bool,
}

/// The functions of a program whose bodies were parsed lazily, with the strictness each
/// inherits.
struct LazyFunctions {
    starts: StartSet,
    strict: bool,
    found: Vec<LazyFunction>,
}

impl<'a> AstVisitor<'a> for LazyFunctions {
    fn interests(&self) -> AstInterests {
        AstInterests::visit(&[AstKind::Function, AstKind::Class])
    }

    fn visit_function(
        &mut self,
        function: &Function<'a>,
        flags: oxc_syntax::scope::ScopeFlags,
    ) -> WalkControl {
        let Some(body) = function.body.as_deref() else {
            return WalkControl::Continue;
        };
        if self.starts.contains(body.span.start) {
            self.found.push(LazyFunction {
                start: function.span.start,
                end: function.span.end,
                expression: function.r#type == oxc_ast::ast::FunctionType::FunctionExpression,
                inherited_strict: self.strict,
            });
            return WalkControl::Skip;
        }
        let strict = self.strict;
        self.strict |= has_use_strict(&body.directives);
        ast_visit::walk_function(self, function, flags);
        self.strict = strict;
        WalkControl::Skip
    }

    fn visit_class(&mut self, class: &oxc_ast::ast::Class<'a>) -> WalkControl {
        let strict = std::mem::replace(&mut self.strict, true);
        ast_visit::walk_class(self, class);
        self.strict = strict;
        WalkControl::Skip
    }
}

#[cfg(test)]
mod tests;
