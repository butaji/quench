//! Syntax checks of a whole text that hold one function's tree at a time.
use super::{arena, has_use_strict, plain_wrapper, sorted, text_alone};
use oxc_ast::ast::Function;
use oxc_span::SourceType;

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

/// `syntax_valid` by one parse that builds no body the skim decides: the skim takes a body
/// only once one scan of its tokens found its syntax and early errors valid
/// (`oxc_parser::SkimmedBody`), so taking every such body loses no error; the bodies it
/// cannot decide parse whole and are checked with the code around them.
pub(crate) fn syntax_valid_skimming(source: &str, source_type: SourceType) -> bool {
    let mut skim = |_: oxc_parser::SkimmedBody<'_>| true;
    // SAFETY: `skim` lives through the parse, which alone calls it.
    let skim = unsafe { oxc_parser::LazyBodySkim::new(&mut skim) };
    outer_verdict(source, source_type, 0, Some(skim), |_| ()).is_some()
}

/// The whole program's tree checked at once.
pub(super) fn syntax_valid_whole(source: &str, source_type: SourceType) -> bool {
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
    match outer_verdict(text, source_type, lazy_from, None, |parsed| {
        lazy_functions(parsed, source_type)
    }) {
        Some(found) => bodies_verdict(text, source_type, found),
        None => Verdict::Invalid,
    }
}

/// `read` of `text` parsed with its function bodies parsed lazily from `lazy_from`, once the code
/// around them has no error; none when it has one, which the whole text has too. A body `skim`
/// takes is neither built nor checked.
fn outer_verdict<R>(
    text: &str,
    source_type: SourceType,
    lazy_from: u32,
    skim: Option<oxc_parser::LazyBodySkim>,
    read: impl FnOnce(&oxc_parser::ParserReturn<'_>) -> R,
) -> Option<R> {
    let allocator = arena(text);
    let parsed = oxc_parser::Parser::new(&allocator, text, source_type)
        .with_options(oxc_parser::ParseOptions {
            lazy_function_bodies: Some(lazy_from),
            lazy_body_skim: skim,
            ..oxc_parser::ParseOptions::default()
        })
        .parse();
    let valid = parsed.diagnostics.is_empty()
        && oxc_semantic::SemanticBuilder::new()
            .with_check_syntax_error(true)
            .build(&parsed.program)
            .diagnostics
            .is_empty();
    valid.then(|| read(&parsed))
}

/// The functions whose bodies `parsed` released, with the strictness each inherits.
fn lazy_functions(
    parsed: &oxc_parser::ParserReturn<'_>,
    source_type: SourceType,
) -> Vec<LazyFunction> {
    if parsed.lazy_function_bodies.is_empty() {
        return Vec::new();
    }
    let mut lazy = LazyFunctions {
        starts: sorted(parsed.lazy_function_bodies.to_vec()),
        strict: source_type.is_module() || has_use_strict(&parsed.program.directives),
        found: Vec::new(),
    };
    oxc_ast_visit::Visit::visit_program(&mut lazy, &parsed.program);
    lazy.found
}

/// Whether each of `found`, the lazily parsed functions of `text`, is valid alone.
fn bodies_verdict(text: &str, source_type: SourceType, found: Vec<LazyFunction>) -> Verdict {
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
    /// Sorted.
    starts: Box<[u32]>,
    strict: bool,
    found: Vec<LazyFunction>,
}

impl<'a> oxc_ast_visit::Visit<'a> for LazyFunctions {
    fn visit_function(&mut self, function: &Function<'a>, flags: oxc_syntax::scope::ScopeFlags) {
        let Some(body) = function.body.as_deref() else {
            return oxc_ast_visit::walk::walk_function(self, function, flags);
        };
        if self.starts.binary_search(&body.span.start).is_ok() {
            self.found.push(LazyFunction {
                start: function.span.start,
                end: function.span.end,
                expression: function.r#type == oxc_ast::ast::FunctionType::FunctionExpression,
                inherited_strict: self.strict,
            });
            return;
        }
        let strict = self.strict;
        self.strict |= has_use_strict(&body.directives);
        oxc_ast_visit::walk::walk_function(self, function, flags);
        self.strict = strict;
    }

    fn visit_class(&mut self, class: &oxc_ast::ast::Class<'a>) {
        let strict = std::mem::replace(&mut self.strict, true);
        oxc_ast_visit::walk::walk_class(self, class);
        self.strict = strict;
    }
}
