//! Compiling one source text (`Engine::specialize_source`): its parse and the checks of its tree.
//! The semantic analysis (`source_analysis`) and the code generator's program (`source_emit`)
//! take the parse up.

use super::source_analysis::{Analysis, analyze_program};
use super::source_emit::{Emission, emit_program};
use super::*;

/// What a source compilation compiles: the text, its name and goal, and the environment it
/// compiles in.
#[cfg_attr(not(feature = "source"), allow(dead_code))]
pub(super) struct SourceRequest<'r> {
    pub(super) source: &'r str,
    pub(super) name: &'r str,
    pub(super) mode: SpecializationMode,
    pub(super) atom_prefix: &'r dyn AtomPrefix,
    pub(super) source_type: SourceType,
    pub(super) module_goal: bool,
    pub(super) capture_script_completion: bool,
    pub(super) inherited_strict: bool,
    pub(super) private_name_overrides: &'r [(String, String)],
    pub(super) annex_b_forbidden_names: &'r [String],
    pub(super) expected_shape: ParsedProgramShape<'r>,
    pub(super) released: ReleasedRecords,
    pub(super) provided_text: Option<crate::bytecode::SourceText>,
}

/// A parsed text with what its parse leaves for the rest of the compilation.
#[cfg_attr(not(feature = "source"), allow(dead_code))]
pub(super) struct Parsing<'a> {
    pub(super) parsed: oxc_parser::ParserReturn<'a>,
    pub(super) facts: lazy_bodies::BodyFacts,
    pub(super) declared_types: crate::bytecode::DeclaredTypes,
    pub(super) data_literal: Option<u32>,
    pub(super) type_names: Option<std::rc::Rc<[crate::bytecode::SavedTypeName]>>,
    /// Whether the text is wrapped in its method, and whether it is an ordinary function's
    /// private-name context (`wrapping_of`).
    pub(super) wrapping: (bool, bool),
}

impl Engine {
    pub(crate) fn specialize_source(
        source: &str,
        name: &str,
        mode: SpecializationMode,
        atom_prefix: &dyn AtomPrefix,
        source_type: SourceType,
        module_goal: bool,
        capture_script_completion: bool,
        inherited_strict: bool,
        private_name_overrides: &[(String, String)],
        annex_b_forbidden_names: &[String],
        expected_shape: ParsedProgramShape<'_>,
        released: ReleasedRecords,
        provided_text: Option<crate::bytecode::SourceText>,
    ) -> Result<ResidualProgram, Vec<Diagnostic>> {
        let request = SourceRequest {
            source,
            name,
            mode,
            atom_prefix,
            source_type,
            module_goal,
            capture_script_completion,
            inherited_strict,
            private_name_overrides,
            annex_b_forbidden_names,
            expected_shape,
            released,
            provided_text,
        };
        Self::compile_source(&request)
    }

    /// The compilation of `request`: its function bodies parsed lazily when the text admits it.
    #[cfg(feature = "source")]
    fn compile_source(request: &SourceRequest<'_>) -> Result<ResidualProgram, Vec<Diagnostic>> {
        // Lazy function bodies apply to source a replay can parse again; a program that does
        // not compile with them compiles eagerly, which reports its own diagnostics.
        // A TypeScript body is checked alone as it is released, and admitted again where it
        // compiles (`lazy_bodies::parse`): a construct admission must reject is found by that
        // check, which fails the lazy compilation so the eager one reports it at load
        // (`BodyFacts::check`). Its declarations are collected where it compiles, against the
        // program's type names (`compile_parsed_again`).
        // A streamed body's first run parses the body lazily, to compile one run of it.
        let shape = request.expected_shape;
        let first_run =
            matches!(shape, ParsedProgramShape::FirstCallChunk(window) if window.first_run());
        if (shape.lazy_functions(
            shape.replayable(
                request.private_name_overrides,
                request.annex_b_forbidden_names,
            ),
            request.source.len(),
        ) || first_run)
            && let Ok(program) = Self::specialize_parsing(request, true, DataLiterals::Admitted)
        {
            return Ok(program);
        }
        Self::specialize_parsing(request, false, DataLiterals::Admitted)
    }

    /// Without the front end (a static image's support) no source compiles: nothing links the
    /// parser.
    #[cfg(not(feature = "source"))]
    fn compile_source(request: &SourceRequest<'_>) -> Result<ResidualProgram, Vec<Diagnostic>> {
        Err(vec![Diagnostic::unsupported(
            request.name,
            "native guest code required: source compilation is unavailable",
        )])
    }

    /// `compile_source`'s parse and compilation of `request`, with the function bodies parsed
    /// lazily when `lazy` (`lazy_bodies`).
    fn specialize_parsing(
        request: &SourceRequest<'_>,
        lazy: bool,
        data_literals: DataLiterals,
    ) -> Result<ResidualProgram, Vec<Diagnostic>> {
        let normalized = early::normalize_hashbang(request.source);
        let located = located_literal(request, &normalized, data_literals);
        let parsed_text = located
            .as_ref()
            .map_or(&*normalized, |literal| literal.substituted.as_str());
        let allocator = lazy_bodies::sized_arena(parsed_text);
        let parsing = parse_request_text(
            request,
            &allocator,
            parsed_text,
            lazy,
            located.as_ref().map(|literal| literal.start),
        );
        lazy_bodies::release_parsed_free_pages(&allocator);
        if !literal_admitted(located.as_ref(), &parsing.parsed) {
            drop(parsing);
            return Self::specialize_parsing(request, lazy, DataLiterals::Parsed);
        }
        let emitted = emit_program(request, &normalized, &allocator, parsing, lazy);
        // The tree is the largest structure of a compilation; the passes that finish the
        // program do not read it, nor the text it was parsed from when that was a copy.
        #[cfg(feature = "profile-memory")]
        program_profile::report_parse_arena(&allocator);
        drop(allocator);
        drop(located);
        finish_emission(emitted)
    }
}

/// The program of an emission: its compiler finishes it, and its native source requests join
/// their set once it is complete.
fn finish_emission(
    emitted: Result<Emission<'_>, Vec<Diagnostic>>,
) -> Result<ResidualProgram, Vec<Diagnostic>> {
    let Emission {
        compiler,
        module,
        native_requests,
    } = emitted?;
    let program = compiler.finish(module)?;
    // Lazy parsing releases function-body ASTs. A native-only build freezes complete
    // diagnostic facts once from source without forcing their bytecode replay; a
    // dynamic one defers that parse to the first diagnostic or write that reads them.
    if !crate::DYNAMIC_EXECUTION_ENABLED {
        crate::vm::freeze_call_sites(&program);
    }
    if let Some((pending, requests)) = native_requests {
        pending.borrow_mut().extend(requests);
    }
    #[cfg(feature = "verify-replay")]
    replay::verify(&program);
    Ok(program)
}

/// The literal of a data script that its parse admits as an empty one (`data_literal`): none
/// for a text that is not a data script. Replay verification compares the tree with one parsed
/// from the text, so it keeps the text.
fn located_literal(
    request: &SourceRequest<'_>,
    normalized: &str,
    data_literals: DataLiterals,
) -> Option<data_literal::DataLiteral> {
    (data_literals == DataLiterals::Admitted
        && !request.source_type.is_typescript()
        && !cfg!(feature = "verify-replay"))
    .then(|| data_literal::locate(normalized))
    .flatten()
}

/// Whether the parse admits the literal `located` names: a text without one always does.
fn literal_admitted(
    located: Option<&data_literal::DataLiteral>,
    parsed: &oxc_parser::ParserReturn<'_>,
) -> bool {
    located.is_none_or(|literal| {
        parsed.diagnostics.is_empty()
            && data_literal::is_top_level_value(&parsed.program, literal.start)
    })
}

/// The body facts a parse of `request` collects, and how it recognizes bodies
/// (`annex_b_targets::Recognize`).
fn body_facts_for(
    request: &SourceRequest<'_>,
) -> (
    std::cell::RefCell<lazy_bodies::BodyFacts>,
    annex_b_targets::Recognize,
) {
    let shape = request.expected_shape;
    let stubbing = shape.stubbing(
        shape.replayable(
            request.private_name_overrides,
            request.annex_b_forbidden_names,
        ),
        request.source.len(),
        request.source_type.is_module(),
    );
    // A recognized body's check needs its call-only facts deferred, or none to find
    // (`BodyFacts::check`): only bodies with no function inside are recognized then.
    // A module checks every body alone (`BodyFacts::checks_every_body`), so a body is never
    // recognized without its tree: a check that declined one would parse it whole again.
    let recognize = if request.module_goal {
        annex_b_targets::Recognize::No
    } else if stubbing.functions {
        annex_b_targets::Recognize::All
    } else {
        annex_b_targets::Recognize::Flat
    };
    let facts = std::cell::RefCell::new(lazy_bodies::BodyFacts::deferring(
        stubbing,
        request.module_goal,
    ));
    facts.borrow_mut().native_source_requests = request
        .atom_prefix
        .native_source_requests()
        .map(|_| (request.atom_prefix.specialized(), Vec::new()));
    (facts, recognize)
}

/// The declarations a parse starts with: a first-call chunk's annotations resolve against its
/// program's top-level names.
fn initial_declared_types(shape: ParsedProgramShape<'_>) -> crate::bytecode::DeclaredTypes {
    let type_names = match shape {
        ParsedProgramShape::FirstCallChunk(window) => window.saved_names(),
        _ => None,
    };
    crate::bytecode::DeclaredTypes {
        type_names,
        ..Default::default()
    }
}

/// Parses `text` for `request` (`lazy_bodies::parse_collecting`), and settles the declarations
/// its annotations make: a first-call chunk's declarations are its program's, with its own
/// admitted ones moved to the program's positions (`merge_chunk_declarations`).
fn parse_request_text<'a>(
    request: &SourceRequest<'_>,
    allocator: &'a Allocator,
    text: &'a str,
    lazy: bool,
    data_literal: Option<u32>,
) -> Parsing<'a> {
    let shape = request.expected_shape;
    let (facts, recognize) = body_facts_for(request);
    let mut declared_types = initial_declared_types(shape);
    let parsed = lazy_bodies::parse_collecting(
        allocator,
        text,
        request.source_type,
        &mut declared_types,
        lazy.then(|| shape.lazy_from()),
        &facts,
        request.inherited_strict,
        recognize,
        request.atom_prefix.native_global_script_calls(),
    );
    // A chunk's compiled names are the chunk's own saved ones, before its declarations merge.
    let type_names = match shape {
        ParsedProgramShape::FirstCallChunk(_) => declared_types.type_names.clone(),
        _ => None,
    };
    merge_chunk_declarations(shape, &mut declared_types);
    Parsing {
        parsed,
        facts: facts.into_inner(),
        declared_types,
        data_literal,
        type_names,
        wrapping: wrapping_of(shape, request.private_name_overrides),
    }
}

/// A first-call chunk's declarations are its program's, for its function
/// (`ChunkWindow::declared`), with the chunk's own admitted ones, in the chunk's positions,
/// moved to the program's (`shift`).
fn merge_chunk_declarations(
    shape: ParsedProgramShape<'_>,
    declared_types: &mut crate::bytecode::DeclaredTypes,
) {
    if let ParsedProgramShape::FirstCallChunk(window) = shape {
        let mut admitted = std::mem::take(declared_types);
        admitted.shift(window.start());
        let mut declared = window.declared();
        declared.append(admitted);
        *declared_types = declared;
    }
}

/// Whether an eval's text is wrapped in its method (`wrapped_eval`), and whether it is an
/// ordinary function's private-name context (`ordinary_private_context`).
pub(super) fn wrapping_of(
    shape: ParsedProgramShape<'_>,
    private_name_overrides: &[(String, String)],
) -> (bool, bool) {
    let ordinary_private_context = matches!(
        shape,
        ParsedProgramShape::Eval(context, _)
            if context.home_atom.is_none() && context.in_function && !private_name_overrides.is_empty()
    );
    let wrapped_eval = matches!(
        shape,
        ParsedProgramShape::Eval(context, _) if context.home_atom.is_some()
    ) || ordinary_private_context;
    (wrapped_eval, ordinary_private_context)
}

/// The parse is checked, then analyzed (`CompilePhase::Analysis`): its early errors and the
/// shape its wrapper takes come first.
pub(super) fn check_and_analyze<'a, 'r>(
    request: &SourceRequest<'r>,
    normalized: &str,
    allocator: &'a Allocator,
    parsing: &mut Parsing<'a>,
    lazy: bool,
) -> Result<Analysis<'r>, Vec<Diagnostic>> {
    #[cfg(feature = "verify-replay")]
    if !lazy {
        lazy_bodies::verify(request.name, normalized, &parsing.parsed.program);
    }
    check_parsed(request, normalized, &mut parsing.parsed)?;
    let (wrapped_eval, ordinary_private_context) = parsing.wrapping;
    if !dynamic_function_source_shape(
        &mut parsing.parsed.program,
        request.expected_shape,
        wrapped_eval,
        ordinary_private_context,
    ) {
        return Err(vec![syntax_diagnostic(
            request.name,
            "SyntaxError: invalid dynamic Function source shape",
            Span::default(),
        )]);
    }
    analyze_program(
        request,
        allocator,
        &mut parsing.parsed,
        &mut parsing.facts,
        &mut parsing.declared_types,
        lazy,
        wrapped_eval,
    )
}

/// The parsed program's checks, in the order the compiler reports them: the parser's errors,
/// the walk's and the RegExp early errors, and the Script completion the program keeps.
fn check_parsed(
    request: &SourceRequest<'_>,
    normalized: &str,
    parsed: &mut oxc_parser::ParserReturn<'_>,
) -> Result<(), Vec<Diagnostic>> {
    parse_errors(request.name, normalized, parsed)?;
    // One walk serves the checks below; each is read in the order the compiler reports them.
    let findings = checks::walk(
        &parsed.program,
        checks::Passes {
            depth: true,
            decorators: request.source_type.is_typescript(),
            eval_return: request.capture_script_completion && request.source_type.is_commonjs(),
            targets: parsed.has_call_assignment_targets,
        },
    );
    reject_findings(request, findings, parsed)?;
    if request.capture_script_completion {
        // CommonJS provides OXC's inherited new.target parsing context;
        // eval still has Script semantics for declarations and scopes.
        parsed.program.source_type =
            SourceType::script().with_typescript(request.source_type.is_typescript());
    }
    Ok(())
}

/// The rejection of a text the parser stopped on: its stack ran out, or it has diagnostics.
fn parse_errors(
    name: &str,
    normalized: &str,
    parsed: &oxc_parser::ParserReturn<'_>,
) -> Result<(), Vec<Diagnostic>> {
    if parsed.stack_exhausted {
        return Err(vec![Diagnostic::stack_exhausted(name)]);
    }
    if parsed.diagnostics.is_empty() {
        return Ok(());
    }
    Err(parsed
        .diagnostics
        .iter()
        .map(|error| Diagnostic::parse_failure(name, normalized, error))
        .collect())
}

/// A syntax error the compiler reports for `name` at `span`.
fn syntax_diagnostic(name: &str, message: impl Into<String>, span: Span) -> Diagnostic {
    Diagnostic {
        kind: DiagnosticKind::Syntax,
        source: name.into(),
        message: message.into(),
        span,
    }
}

/// The rejections the walk of a parsed tree and the RegExp early errors make, in the order the
/// compiler reports them.
fn reject_findings(
    request: &SourceRequest<'_>,
    findings: checks::Findings,
    parsed: &oxc_parser::ParserReturn<'_>,
) -> Result<(), Vec<Diagnostic>> {
    let name = request.name;
    if findings.stack_exhausted {
        return Err(vec![Diagnostic::stack_exhausted(name)]);
    }
    if let Some((span, message)) = findings.decorator {
        let mut diagnostic = Diagnostic::unsupported(name, message);
        diagnostic.span = span;
        return Err(vec![diagnostic]);
    }
    if let Some(error) = early::regexp_early_error(parsed) {
        return Err(vec![match error {
            early::RegExpEarlyError::StackExhausted => Diagnostic::stack_exhausted(name),
            early::RegExpEarlyError::Syntax(message) => {
                syntax_diagnostic(name, message, Span::default())
            }
        }]);
    }
    if let Some(span) = findings.eval_return {
        return Err(vec![syntax_diagnostic(
            name,
            RETURN_OUTSIDE_FUNCTION_IN_EVAL,
            span,
        )]);
    }
    if let Some(span) = findings.invalid_target {
        let message = "SyntaxError: invalid assignment target";
        return Err(vec![syntax_diagnostic(name, message, span)]);
    }
    Ok(())
}
