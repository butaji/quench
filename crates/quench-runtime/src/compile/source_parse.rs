//! Compiling one source text (`Engine::specialize_source`): its parse and early errors, its
//! semantic analysis, and the code generator's program for it.

use super::*;

/// What a source compilation compiles: the text, its name and goal, and the environment it
/// compiles in.
#[cfg_attr(not(feature = "source"), allow(dead_code))]
struct SourceRequest<'r> {
    source: &'r str,
    name: &'r str,
    mode: SpecializationMode,
    atom_prefix: &'r dyn AtomPrefix,
    source_type: SourceType,
    module_goal: bool,
    capture_script_completion: bool,
    inherited_strict: bool,
    private_name_overrides: &'r [(String, String)],
    annex_b_forbidden_names: &'r [String],
    expected_shape: ParsedProgramShape<'r>,
    released: ReleasedRecords,
    provided_text: Option<crate::bytecode::SourceText>,
}

/// A parsed text with what its parse leaves for the rest of the compilation.
#[cfg_attr(not(feature = "source"), allow(dead_code))]
struct Parsing<'a> {
    parsed: oxc_parser::ParserReturn<'a>,
    facts: lazy_bodies::BodyFacts,
    declared_types: crate::bytecode::DeclaredTypes,
    data_literal: Option<u32>,
    type_names: Option<std::rc::Rc<[crate::bytecode::SavedTypeName]>>,
    /// Whether the text is wrapped in its method, and whether it is an ordinary function's
    /// private-name context (`wrapping_of`).
    wrapping: (bool, bool),
}

/// The native source requests a program makes, with the set they join once it compiles.
type NativeRequests<'r> = Option<(
    &'r std::cell::RefCell<std::collections::BTreeSet<NativeSourceKey>>,
    Vec<NativeSourceKey>,
)>;

/// What the semantic analysis leaves for the code generator (`analyze_program`).
#[cfg_attr(not(feature = "source"), allow(dead_code))]
struct Analysis<'r> {
    private_name_ids: FxHashMap<(u32, u32), u32>,
    private_name_labels: FxHashMap<(u32, u32), String>,
    prototype_unobservable: FxHashSet<u32>,
    private_aliases: FxHashMap<u32, String>,
    native_requests: NativeRequests<'r>,
    #[cfg(feature = "verify-replay")]
    free_names: free_names::FreeNames,
}

/// The code generator's compiler for a parsed program, and what finishing it still needs.
#[cfg_attr(not(feature = "source"), allow(dead_code))]
struct Emission<'a> {
    compiler: Compiler<'a>,
    module: ModuleParts,
    native_requests: NativeRequests<'a>,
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
            shape.replayable(request.private_name_overrides, request.annex_b_forbidden_names),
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
        shape.replayable(request.private_name_overrides, request.annex_b_forbidden_names),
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
    // A first-call chunk's annotations resolve against its program's top-level names.
    let saved_names = match shape {
        ParsedProgramShape::FirstCallChunk(window) => window.saved_names(),
        _ => None,
    };
    let mut declared_types = crate::bytecode::DeclaredTypes {
        type_names: saved_names,
        ..Default::default()
    };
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
fn wrapping_of(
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

/// The parse of `parsing` is checked, then analyzed (`CompilePhase::Analysis`): its early errors
/// and the shape its wrapper takes come first.
fn check_and_analyze<'a>(
    request: &SourceRequest<'a>,
    normalized: &str,
    allocator: &'a Allocator,
    parsing: &mut Parsing<'a>,
    lazy: bool,
) -> Result<Analysis<'a>, Vec<Diagnostic>> {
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
        return Err(vec![syntax_diagnostic(name, RETURN_OUTSIDE_FUNCTION_IN_EVAL, span)]);
    }
    if let Some(span) = findings.invalid_target {
        let message = "SyntaxError: invalid assignment target";
        return Err(vec![syntax_diagnostic(name, message, span)]);
    }
    Ok(())
}

/// The semantic analysis of the parsed program (`CompilePhase::Analysis`): the private names,
/// the functions no text observes the prototype of, and the imports the types elide. A lazily
/// parsed program's facts join them.
fn analyze_program<'a, 'r>(
    request: &SourceRequest<'r>,
    allocator: &'a Allocator,
    parsed: &mut oxc_parser::ParserReturn<'a>,
    facts: &mut lazy_bodies::BodyFacts,
    declared_types: &mut crate::bytecode::DeclaredTypes,
    lazy: bool,
    wrapped_eval: bool,
) -> Result<Analysis<'r>, Vec<Diagnostic>> {
    compile_phase_boundary(CompilePhase::Analysis);
    let inherited_directive =
        add_use_strict(&mut parsed.program, allocator, request.inherited_strict);
    let semantic = semantic_stats::checked_semantic(
        &parsed.program,
        request.name,
        request.expected_shape.checked_at_load(),
    )?;
    let mut private_name_ids = private_name_ids(&semantic.semantic);
    let mut private_name_labels = private_name_labels(&semantic.semantic);
    let mut prototype_unobservable = call_only::prototype_unobservable_functions(
        &semantic.semantic,
        &parsed.program,
        &Default::default(),
    );
    #[cfg(feature = "verify-replay")]
    let free_names = free_names::free_names(&semantic.semantic, &parsed.program);
    let inherited_private_ids =
        wrapped_eval.then(|| inherited_class_private_ids(&parsed.program, &private_name_ids));
    let private_aliases = private_name_aliases(
        request.private_name_overrides,
        &private_name_ids,
        &private_name_labels,
        inherited_private_ids.as_ref(),
    );
    let mut native_requests = native_requests_of(request, &parsed.program, &semantic);
    let type_only_imports = module_type_only_imports(request, &parsed.program, &semantic, facts);
    drop(semantic);
    parsed
        .program
        .directives
        .drain(..usize::from(inherited_directive));
    typescript::elide_type_only_imports(&mut parsed.program, &type_only_imports, declared_types);
    if lazy {
        merge_lazy_facts(
            request.name,
            parsed,
            facts,
            &mut private_name_ids,
            &mut private_name_labels,
            &mut prototype_unobservable,
            &mut native_requests,
        )?;
    }
    Ok(Analysis {
        private_name_ids,
        private_name_labels,
        prototype_unobservable,
        private_aliases,
        native_requests,
        #[cfg(feature = "verify-replay")]
        free_names,
    })
}

/// The native source requests a program makes, with the set they join, where the atom prefix
/// keeps one (`native_source_requests`).
fn native_requests_of<'r>(
    request: &SourceRequest<'r>,
    program: &Program<'_>,
    semantic: &oxc_semantic::SemanticBuilderReturn<'_>,
) -> NativeRequests<'r> {
    request.atom_prefix.native_source_requests().map(|pending| {
        (
            pending,
            Engine::native_source_requests(
                program,
                semantic.semantic.scoping(),
                request.atom_prefix.specialized(),
                request.atom_prefix.native_global_script_calls(),
            ),
        )
    })
}

/// The imports of a module that only its types use, which the program elides
/// (`typescript::type_only_imports`); none outside a module.
fn module_type_only_imports(
    request: &SourceRequest<'_>,
    program: &Program<'_>,
    semantic: &oxc_semantic::SemanticBuilderReturn<'_>,
    facts: &lazy_bodies::BodyFacts,
) -> Vec<Span> {
    if !request.module_goal {
        return Vec::new();
    }
    typescript::type_only_imports(program, semantic.semantic.scoping(), &|name| {
        facts.free_names.reads(name)
    })
}

/// The private names of the class an eval wrapped in a method declares as its own field
/// initializers' (`inherited_class_private_ids`), by their ids.
fn inherited_class_private_ids(
    program: &Program<'_>,
    private_name_ids: &FxHashMap<(u32, u32), u32>,
) -> FxHashSet<u32> {
    let mut ids = FxHashSet::default();
    if let [Statement::ExpressionStatement(statement)] = program.body.as_slice()
        && let Expression::ClassExpression(class) = statement.expression.without_parentheses()
    {
        for element in &class.body.body {
            if let ClassElement::PropertyDefinition(field) = element {
                let span = field.key.span();
                if let Some(id) = private_name_ids.get(&(span.start, span.end)) {
                    ids.insert(*id);
                }
            }
        }
    }
    ids
}

/// The private names a text inherits under the identities of `overrides`, by their labels
/// (`private_name_overrides`); `inherited` limits them to the ids an eval's class declares.
fn private_name_aliases(
    overrides: &[(String, String)],
    private_name_ids: &FxHashMap<(u32, u32), u32>,
    private_name_labels: &FxHashMap<(u32, u32), String>,
    inherited: Option<&FxHashSet<u32>>,
) -> FxHashMap<u32, String> {
    private_name_ids
        .iter()
        .filter_map(|(span, id)| {
            if inherited.is_some_and(|ids| !ids.contains(id)) {
                return None;
            }
            let label = private_name_labels.get(span)?;
            let (_, identity) = overrides.iter().find(|(name, _)| name == label)?;
            Some((*id, identity.clone()))
        })
        .collect()
}

/// Merges a lazily parsed program's facts into the analysis, as its bodies were released
/// (`lazy_bodies::BodyFacts::check`).
fn merge_lazy_facts(
    name: &str,
    parsed: &oxc_parser::ParserReturn<'_>,
    facts: &mut lazy_bodies::BodyFacts,
    private_name_ids: &mut FxHashMap<(u32, u32), u32>,
    private_name_labels: &mut FxHashMap<(u32, u32), String>,
    prototype_unobservable: &mut FxHashSet<u32>,
    native_requests: &mut NativeRequests<'_>,
) -> Result<(), Vec<Diagnostic>> {
    if facts.failed || parsed.lazy_methods_kept {
        return Err(vec![Diagnostic::unsupported(
            name,
            "SyntaxError: a lazily parsed function body does not check alone",
        )]);
    }
    let first_private_id = private_name_ids.values().max().map_or(0, |id| id + 1);
    if let Some((_, requests)) = std::mem::take(&mut facts.native_source_requests)
        && let Some((_, pending)) = native_requests
    {
        pending.extend(requests);
    }
    private_name_ids.extend(
        std::mem::take(&mut facts.private_name_ids)
            .into_iter()
            .map(|(span, id)| (span, first_private_id + id)),
    );
    private_name_labels.extend(std::mem::take(&mut facts.private_name_labels));
    prototype_unobservable.extend(std::mem::take(&mut facts.prototype_unobservable));
    Ok(())
}

/// The code generator's program for `request`: the parse is checked and analyzed, then its
/// compiler is set up and the program emitted. The parse is dropped here, before the program
/// finishes.
fn emit_program<'a, 'x>(
    request: &SourceRequest<'a>,
    normalized: &'a str,
    allocator: &'x Allocator,
    mut parsing: Parsing<'x>,
    lazy: bool,
) -> Result<Emission<'a>, Vec<Diagnostic>> {
    let mut analysis = check_and_analyze(request, normalized, allocator, &mut parsing, lazy)?;
    compile_phase_boundary(CompilePhase::CodeGeneration);
    let (wrapped_eval, ordinary_private_context) = parsing.wrapping;
    let eval_context = eval_context_of(
        &mut parsing.parsed.program,
        allocator,
        request.name,
        request.expected_shape,
        wrapped_eval,
        ordinary_private_context,
    )?;
    let mut compiler = start_compiler(request, normalized, &mut parsing.parsed.program, &mut analysis);
    compiler.data_literal = parsing.data_literal;
    compiler.declared_types = std::mem::take(&mut parsing.declared_types);
    compiler.type_names = parsing.type_names.take();
    compiler.eval_context = eval_context;
    configure_compiler(&mut compiler, request, &parsing.parsed.program, &mut parsing.facts);
    configure_names(&mut compiler, request, &mut analysis, &parsing.parsed.program);
    let (compiler, module) = compiler.program(
        &parsing.parsed.program,
        request.module_goal,
        request.inherited_strict,
    )?;
    Ok(Emission {
        compiler,
        module,
        native_requests: analysis.native_requests.take(),
    })
}

/// The compiler for `request` over `text`: the first call chunk's own, placed in its program,
/// or a fresh one. Its analysis facts move into it (`configure_names`).
fn start_compiler<'a>(
    request: &SourceRequest<'a>,
    text: &'a str,
    program: &mut Program<'_>,
    analysis: &mut Analysis<'_>,
) -> Compiler<'a> {
    let private_name_ids = std::mem::take(&mut analysis.private_name_ids);
    match request.expected_shape {
        ParsedProgramShape::FirstCallChunk(window) => window.compiler(
            request.name,
            request.mode,
            request.atom_prefix,
            program,
            private_name_ids,
            &mut analysis.private_name_labels,
            &mut analysis.prototype_unobservable,
        ),
        _ => Compiler::new(
            request.name,
            text,
            request.mode,
            request.atom_prefix,
            private_name_ids,
        ),
    }
}

/// The compiler's program-shaped facts, which the parse settles: the source text, its source
/// type, what a replay keeps, and the first-call plan with the streamed bodies' positions.
fn configure_compiler(
    compiler: &mut Compiler<'_>,
    request: &SourceRequest<'_>,
    program: &Program<'_>,
    facts: &mut lazy_bodies::BodyFacts,
) {
    compiler.provided_text = request.provided_text.clone();
    compiler.source_type = request.source_type;
    compiler.replayable_source = request
        .expected_shape
        .replayable(request.private_name_overrides, request.annex_b_forbidden_names);
    compiler.first_call.plan(
        request.expected_shape,
        compiler.replayable_source,
        program,
        request.inherited_strict,
        (
            std::mem::take(&mut facts.free_names),
            std::mem::take(&mut facts.call_only_found),
        ),
    );
    compiler.streamed = std::mem::take(&mut facts.streamed);
    compiler.stream_candidates = std::mem::take(&mut facts.stream_candidates);
    compiler.checked_bodies = std::mem::take(&mut facts.checked);
    if let ParsedProgramShape::FirstCallChunk(window) = request.expected_shape {
        shift_chunk_positions(compiler, window.start());
    }
    compiler.load_encoding = (compiler.replayable_source
        && request.released == ReleasedRecords::Encoded)
        .then(Default::default);
    compiler.capture_script_completion = request.capture_script_completion;
}

/// Moves a first-call chunk's positions, which its text parsed alone gave, to where its
/// functions lie in the program.
fn shift_chunk_positions(compiler: &mut Compiler<'_>, delta: u32) {
    compiler.streamed = compiler.streamed.iter().map(|start| start + delta).collect();
    compiler.stream_candidates = compiler
        .stream_candidates
        .iter()
        .map(|start| start + delta)
        .collect();
    compiler.first_call.free_names =
        std::mem::take(&mut compiler.first_call.free_names).shifted(delta);
    compiler
        .first_call
        .call_only_found
        .iter_mut()
        .for_each(|(start, end)| (*start, *end) = (*start + delta, *end + delta));
}

/// The names the analysis resolved for the code generator: the private names, the functions
/// whose prototypes no text observes, and the annex B collisions an eval's caller forbids.
fn configure_names(
    compiler: &mut Compiler<'_>,
    request: &SourceRequest<'_>,
    analysis: &mut Analysis<'_>,
    program: &Program<'_>,
) {
    compiler.prototype_unobservable = std::mem::take(&mut analysis.prototype_unobservable);
    #[cfg(feature = "verify-replay")]
    {
        compiler.free_names = std::mem::take(&mut analysis.free_names);
    }
    compiler.private_name_labels = std::mem::take(&mut analysis.private_name_labels);
    compiler.private_name_overrides = std::mem::take(&mut analysis.private_aliases);
    // Only an eval's caller forbids names (its lexical bindings); without one no function
    // collides, and the walk would find nothing to keep.
    if !request.annex_b_forbidden_names.is_empty() {
        compiler.eval_annex_b_collisions = early::annex_b_function_names(&program.body)
            .into_iter()
            .filter_map(|(span, name)| {
                request
                    .annex_b_forbidden_names
                    .contains(&name)
                    .then_some(span)
            })
            .collect();
    }
}
