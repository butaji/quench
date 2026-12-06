//! A lazily parsed function's text parsed again alone, where the function compiles.
use super::{parse, stand_in};
use crate::compile::{Compiler, SourceOffset};
use crate::compile::first_call::{FreeNameCheck, FreeNames, alone_function};
use oxc_allocator::Allocator;
use oxc_ast::ast::{
    ArrowFunctionBody, ArrowFunctionExpression, Expression, Function, Program, Statement,
};
use oxc_span::SourceType;
use rustc_hash::FxHashSet;

/// A function's text parsed again alone, with every position an offset into the program's
/// text.
pub(in crate::compile) struct Reparsed<'a> {
    pub(in crate::compile) program: Program<'a>,
    /// The declarations the body's admission found, at the program's positions, and the names they
    /// resolve against (`DeclaredTypes::type_names`): the body's own, saved for the bodies in it.
    pub(in crate::compile) declared: crate::bytecode::DeclaredTypes,
}

impl<'a> Reparsed<'a> {
    /// The function parsed again.
    pub(in crate::compile) fn function(&self) -> Option<&Function<'a>> {
        alone_function(&self.program)
    }

    /// The arrow function parsed again, in its wrapper (`replay::arrow_wrapper`).
    pub(in crate::compile) fn arrow(&self) -> Option<&ArrowFunctionExpression<'a>> {
        crate::compile::replay::wrapped_arrow(&self.program)
    }

    /// Where the body of the function, or of the arrow, parsed again starts.
    fn own_body_start(program: &Program<'a>) -> Option<SourceOffset> {
        use crate::compile::replay::{wrapped_arrow, wrapped_class_method, wrapped_object_method};
        if let Some(function) = alone_function(program).or_else(|| wrapped_object_method(program)) {
            return function
                .body
                .as_ref()
                .map(|body| SourceOffset(body.span.start));
        }
        if let Some(method) = wrapped_class_method(program) {
            return method
                .value
                .body
                .as_ref()
                .map(|body| SourceOffset(body.span.start));
        }
        match &wrapped_arrow(program)?.body {
            ArrowFunctionBody::FunctionBody(body) => Some(SourceOffset(body.span.start)),
            _ => None,
        }
    }

    /// The function parsed again, to change.
    pub(in crate::compile) fn function_mut(&mut self) -> Option<&mut Function<'a>> {
        match self.program.body.first_mut()? {
            Statement::FunctionDeclaration(function) => Some(function),
            Statement::ExpressionStatement(statement) => match &mut statement.expression {
                Expression::FunctionExpression(function) => Some(function),
                Expression::ParenthesizedExpression(parenthesized) => {
                    match &mut parenthesized.expression {
                        Expression::FunctionExpression(function) => Some(function),
                        _ => None,
                    }
                }
                _ => None,
            },
            _ => None,
        }
    }
}

/// Which bodies inside a function parsed again are released.
pub(in crate::compile) enum Nesting<'s> {
    /// Those the parser releases (`ParseOptions::lazy_function_bodies`): a load's, whose
    /// free names (`first_call::free_names`) join the given ones.
    Parse(&'s mut FreeNames, bool),
    /// Those of the given starts, in the program's text, the load released: a replay's,
    /// which compiles as the load did whatever the parser's choices.
    Recorded(&'s FxHashSet<SourceOffset>),
}

/// A first-call chunk's `text`, a function's source with its function at `offset`, parsed with the
/// bodies inside the function skimmed where they may compile on first call too: their free names
/// join `found` at their places in the program's text, `delta` past their places in `text`.
pub(in crate::compile) fn parse_chunk<'a>(
    allocator: &'a Allocator,
    text: &'a str,
    offset: u32,
    delta: u32,
    inherited_strict: bool,
    found: &mut FreeNames,
    typescript: bool,
    declared: &mut crate::bytecode::DeclaredTypes,
) -> oxc_parser::ParserReturn<'a> {
    let names = std::cell::RefCell::new(FreeNameCheck::new(found, delta, true));
    let mut skim = |body: oxc_parser::SkimmedBody<'_>| names.borrow_mut().skim(body, text);
    // SAFETY: `skim` lives through the parse, which alone calls it.
    let skim = unsafe { oxc_parser::LazyBodySkim::new(&mut skim) };
    parse(
        allocator,
        text,
        SourceType::script().with_typescript(typescript),
        Some(offset + 1),
        None,
        Some(skim),
        inherited_strict,
        false,
        crate::compile::annex_b_targets::Recognize::No,
        None,
        Some(declared),
    )
}

/// The bodies of `program`, a function's text parsed again at `offset`, which the load released
/// (`starts`, in the program's text, `delta` past it) stand in, but the function's own.
fn stand_in_recorded<'a>(
    allocator: &'a Allocator,
    program: &mut Program<'a>,
    starts: impl Iterator<Item = SourceOffset>,
    (offset, delta): (u32, u32),
    len: usize,
) {
    let own = Reparsed::own_body_start(program);
    let inside: FxHashSet<SourceOffset> = starts
        .map(|SourceOffset(start)| SourceOffset(start.wrapping_sub(delta)))
        .filter(|start| start.0 > offset && (start.0 as usize) < len && Some(*start) != own)
        .collect();
    stand_in(allocator, program, &inside);
}

/// `text`, a function's source at `offset` wrapped for the context it is compiled in, parsed
/// again with the bodies inside it released as `nesting` says; positions move by `delta`
/// into the program's text.
pub(in crate::compile) fn reparse<'a>(
    allocator: &'a Allocator,
    text: &'a str,
    offset: u32,
    delta: u32,
    source_type: SourceType,
    nesting: Nesting<'_>,
    saved_names: Option<std::rc::Rc<[crate::bytecode::SavedTypeName]>>,
) -> Result<Reparsed<'a>, ReparseFailure> {
    // The bodies inside whose free names and ends a parse before found are skipped unread: a
    // body nested deep is otherwise read again by each function around it that compiles.
    let mut known = rustc_hash::FxHashMap::default();
    let (names, recorded) = nesting_parts(nesting, text, offset, delta, &mut known);
    let skip = |start: u32| known.get(&SourceOffset(start)).copied();
    let lazy_from = names.is_some().then_some(offset + 1);
    let skipping = (!known.is_empty()).then_some(&skip);
    let (mut parsed, declared) = parse_hooked(
        allocator,
        text,
        source_type,
        lazy_from,
        names,
        skipping,
        saved_names,
    );
    stand_in_if_recorded(
        allocator,
        &mut parsed.program,
        recorded,
        (offset, delta),
        text.len(),
    );
    finish_reparse(parsed, declared, delta)
}

/// The parse of `text` with its lazy-body hooks: `names` checks or skims the bodies it is given,
/// and `skip` skips the known ones unread where the parse checks.
fn parse_hooked<'a>(
    allocator: &'a Allocator,
    text: &'a str,
    source_type: SourceType,
    lazy_from: Option<u32>,
    names: Option<FreeNameCheck<'_>>,
    skip: Option<&impl Fn(u32) -> Option<u32>>,
    saved_names: Option<std::rc::Rc<[crate::bytecode::SavedTypeName]>>,
) -> (oxc_parser::ParserReturn<'a>, crate::bytecode::DeclaredTypes) {
    let names = std::cell::RefCell::new(names);
    let mut check = check_hook(&names);
    let mut skim = skim_hook(&names, text);
    // A direct eval's chunk skims the bodies inside it and checks none (`FreeNameCheck::checks`);
    // any other parse checks them, recognized where it can be, and skips the known ones unread.
    let checks = names.borrow().as_ref().is_none_or(FreeNameCheck::checks);
    let skips = skip.filter(|_| {
        checks && lazy_from.is_some() && crate::trace::Dev::Recognize.value() != Some("noskip")
    });
    // SAFETY: `skip` lives through the parse, which alone calls it.
    let skips = skips.map(|skip| unsafe { oxc_parser::LazyBodySkip::new(skip) });
    // SAFETY: `check` and `skim` live through the parse, which alone calls them.
    let check = lazy_from
        .filter(|_| checks)
        .map(|_| unsafe { oxc_parser::LazyBodyCheck::new(&mut check) });
    let skim = lazy_from
        .filter(|_| !checks)
        .map(|_| unsafe { oxc_parser::LazyBodySkim::new(&mut skim) });
    parse_reparsed(
        allocator,
        text,
        source_type,
        lazy_from,
        check,
        skim,
        skips,
        saved_names,
    )
}

/// The lazy-body check over `names`: each body the parser hands it is checked against the free
/// names (`FreeNameCheck::check`).
fn check_hook<'n, 's>(
    names: &'n std::cell::RefCell<Option<FreeNameCheck<'s>>>,
) -> impl FnMut(oxc_parser::LazyBody<'_, '_>) -> bool + 'n {
    |body| {
        if let Some(names) = names.borrow_mut().as_mut() {
            names.check(body);
        }
        true
    }
}

/// The lazy-body skim over `names`: each body the parser hands it is skimmed for its free names
/// in `text`, where `names` keeps them (`FreeNameCheck::skim`).
fn skim_hook<'n, 's>(
    names: &'n std::cell::RefCell<Option<FreeNameCheck<'s>>>,
    text: &'n str,
) -> impl FnMut(oxc_parser::SkimmedBody<'_>) -> bool + 'n {
    |body| {
        names
            .borrow_mut()
            .as_mut()
            .is_some_and(|names| names.skim(body, text))
    }
}

/// The free names a parse checks against (`FreeNameCheck`), or the starts a replay released
/// (`Nesting::Recorded`), with the bodies `found` holds inside `text` joining `known`.
fn nesting_parts<'s>(
    nesting: Nesting<'s>,
    text: &str,
    offset: u32,
    delta: u32,
    known: &mut rustc_hash::FxHashMap<SourceOffset, u32>,
) -> (Option<FreeNameCheck<'s>>, Option<&'s FxHashSet<SourceOffset>>) {
    match nesting {
        Nesting::Parse(found, direct) => {
            extend_known(known, found, text, offset, delta);
            (Some(FreeNameCheck::new(found, delta, direct)), None)
        }
        Nesting::Recorded(starts) => (None, Some(starts)),
    }
}

/// The parse of a function's text again with its lazy-body hooks, and the types it declares.
fn parse_reparsed<'a>(
    allocator: &'a Allocator,
    text: &'a str,
    source_type: SourceType,
    lazy_from: Option<u32>,
    check: Option<oxc_parser::LazyBodyCheck>,
    skim: Option<oxc_parser::LazyBodySkim>,
    skip: Option<oxc_parser::LazyBodySkip>,
    saved_names: Option<std::rc::Rc<[crate::bytecode::SavedTypeName]>>,
) -> (oxc_parser::ParserReturn<'a>, crate::bytecode::DeclaredTypes) {
    let mut declared = crate::bytecode::DeclaredTypes {
        type_names: saved_names,
        ..Default::default()
    };
    let parsed = parse(
        allocator,
        text,
        source_type,
        lazy_from,
        check,
        skim,
        false,
        false,
        crate::compile::annex_b_targets::Recognize::All,
        skip,
        Some(&mut declared),
    );
    (parsed, declared)
}

/// `stand_in_recorded` for the starts a replay released, when the parse was given them.
fn stand_in_if_recorded<'a>(
    allocator: &'a Allocator,
    program: &mut Program<'a>,
    recorded: Option<&FxHashSet<SourceOffset>>,
    (offset, delta): (u32, u32),
    len: usize,
) {
    if let Some(starts) = recorded {
        stand_in_recorded(
            allocator,
            program,
            starts.iter().copied(),
            (offset, delta),
            len,
        );
    }
}

/// The bodies of `found` that lie in `text` (a function at `offset`, `delta` past its place in the
/// program), keyed by their starts in `text`, with their ends.
fn extend_known(
    known: &mut rustc_hash::FxHashMap<SourceOffset, u32>,
    found: &FreeNames,
    text: &str,
    offset: u32,
    delta: u32,
) {
    let from = delta.wrapping_add(offset + 1);
    if let Some(to) = from.checked_add((text.len() as u32).saturating_sub(offset + 1)) {
        known.extend(
            found
                .ends_in(from..to)
                .map(|(SourceOffset(start), end)| {
                    (
                        SourceOffset(start.wrapping_sub(delta)),
                        end.wrapping_sub(delta),
                    )
                }),
        );
    }
}

/// The parse's verdict on `parsed`: its depth and diagnostics are checked here, where the function
/// compiles; its spans and type names move by `delta` into the program's text.
fn finish_reparse<'a>(
    mut parsed: oxc_parser::ParserReturn<'a>,
    mut declared: crate::bytecode::DeclaredTypes,
    delta: u32,
) -> Result<Reparsed<'a>, ReparseFailure> {
    if parsed.stack_exhausted || crate::compile::stack::validate(&parsed.program).is_err() {
        return Err(ReparseFailure::StackExhausted);
    }
    if !parsed.diagnostics.is_empty() {
        return Err(ReparseFailure::Diagnostics);
    }
    oxc_ast_visit::VisitMut::visit_program(
        &mut crate::compile::replay::ShiftSpans(delta),
        &mut parsed.program,
    );
    declared.shift(delta);
    Ok(Reparsed {
        program: parsed.program,
        declared,
    })
}

/// Why a function's text does not parse again alone (`reparse`).
pub(in crate::compile) enum ReparseFailure {
    /// Its tree is deeper than the stack admits.
    StackExhausted,
    /// Its parse reports an error.
    Diagnostics,
}

impl Compiler<'_> {
    /// `text` parsed again alone into `allocator` for a released body (`reparse`, its positions
    /// moved by `delta`), with its declarations joined to the program's. Returns the parse, and
    /// the type names its declarations were admitted with, which the body resolves against.
    pub(in crate::compile) fn reparse_released<'a>(
        &mut self,
        allocator: &'a Allocator,
        text: &'a str,
        offset: u32,
        delta: u32,
    ) -> (
        Result<Reparsed<'a>, ReparseFailure>,
        Option<std::rc::Rc<[crate::bytecode::SavedTypeName]>>,
    ) {
        let saved_names = self.body_type_names();
        let nesting = if self.replays.replay_target.is_some() {
            Nesting::Recorded(&self.lazy.lazy_bodies)
        } else {
            Nesting::Parse(&mut self.first_call.free_names, self.first_call.direct)
        };
        let mut reparsed = reparse(
            allocator,
            text,
            offset,
            delta,
            self.source_type,
            nesting,
            saved_names,
        );
        let names = match reparsed.as_mut() {
            Ok(reparsed) => {
                let declared = std::mem::take(&mut reparsed.declared);
                let names = declared.type_names.clone();
                self.script.declared_types.append(declared);
                names
            }
            Err(_) => None,
        };
        (reparsed, names)
    }
}
