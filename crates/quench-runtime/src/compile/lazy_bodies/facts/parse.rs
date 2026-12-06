//! The free names and facts the parse of a source gives its bodies.
use super::*;

/// Whether a body is too deep to walk, or holds an Annex B call assignment target no runtime
/// accepts (`checked_by_parse`).
pub(super) fn deep_or_misplaced_target(program: &Program<'_>) -> bool {
    crate::compile::stack::validate(program).is_err()
        || crate::compile::annex_b_targets::invalid_target(program).is_some()
}

/// A body's free names from the parse's (`LazyBody::early`), as `first_call::free_names`
/// gives them: with a declaration's own name, None where the body may reach its scopes by
/// name.
pub(in crate::compile) fn parse_free_names(
    program: &Program<'_>,
    early: &[&str],
    bounded: &dyn Fn(SourceOffset) -> bool,
) -> Option<(SourceOffset, Box<[Box<str>]>)> {
    if crate::compile::first_call::reaches_scopes_by_name(program, bounded) {
        return None;
    }
    let (start, own) = match program.body.first()? {
        Statement::FunctionDeclaration(function) => (
            SourceOffset(function.span.start),
            function.id.as_ref().map(|id| id.name.as_str()),
        ),
        _ => (crate::compile::first_call::alone_start(program)?, None),
    };
    let mut names: Vec<Box<str>> = early.iter().copied().chain(own).map(Box::from).collect();
    names.sort_unstable();
    names.dedup();
    Some((start, names.into_boxed_slice()))
}

/// `source` parsed as a compilation parses it, the bodies of its functions starting at or
/// after `lazy` released when set. Where the functions compile on first call (`skim`), each
/// body is skimmed into `facts` where the skim takes it. A body the skim declines parses whole,
/// and is checked and recognized without its tree where it can be (`recognize`), unless the
/// arrows compile on first call too (`arrows`: a direct eval's, whose declined bodies stay
/// unchecked, as its chunks check them).
pub(in crate::compile) fn parse_collecting<'a>(
    allocator: &'a Allocator,
    source: &'a str,
    source_type: SourceType,
    declared: &mut crate::bytecode::DeclaredTypes,
    lazy: Option<u32>,
    facts: &RefCell<BodyFacts>,
    inherited_strict: bool,
    recognize: crate::compile::annex_b_targets::Recognize,
    global_script_calls: &[(String, String)],
) -> oxc_parser::ParserReturn<'a> {
    parse_hooked(
        allocator,
        source,
        source_type,
        declared,
        lazy,
        facts,
        inherited_strict,
        recognize,
        global_script_calls,
    )
}

fn parse_hooked<'a>(
    allocator: &'a Allocator,
    source: &'a str,
    source_type: SourceType,
    declared: &mut crate::bytecode::DeclaredTypes,
    lazy: Option<u32>,
    facts: &RefCell<BodyFacts>,
    inherited_strict: bool,
    recognize: crate::compile::annex_b_targets::Recognize,
    global_script_calls: &[(String, String)],
) -> oxc_parser::ParserReturn<'a> {
    let (direct, skimming) = {
        let facts = facts.borrow();
        (lazy.is_some() && facts.arrows, lazy.is_some() && facts.skim)
    };
    let mut check =
        |body: oxc_parser::LazyBody<'_, '_>| facts.borrow_mut().check(body, global_script_calls);
    let mut skim = |body: oxc_parser::SkimmedBody<'_>| facts.borrow_mut().skim(body, source);
    // SAFETY: `check` and `skim` live through the parse, which alone calls them.
    let (check, skim) = unsafe {
        (
            (lazy.is_some() && !direct).then(|| oxc_parser::LazyBodyCheck::new(&mut check)),
            skimming.then(|| oxc_parser::LazyBodySkim::new(&mut skim)),
        )
    };
    super::super::parse(
        allocator,
        source,
        source_type,
        lazy,
        check,
        skim,
        inherited_strict,
        true,
        recognize,
        None,
        Some(declared),
    )
}
