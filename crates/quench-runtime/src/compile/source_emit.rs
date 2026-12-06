//! The code generator's program for a parsed source (`Compiler::program`): the compiler, set up
//! from the parse and the analysis, emits it, and the program's first-call plan is made.

use super::source_analysis::{Analysis, NativeRequests};
use super::source_parse::{Parsing, SourceRequest, check_and_analyze};
use super::*;

/// The compiler of a parsed program, with what finishing the program still needs.
#[cfg_attr(not(feature = "source"), allow(dead_code))]
pub(super) struct Emission<'a> {
    pub(super) compiler: Compiler<'a>,
    pub(super) module: ModuleParts,
    pub(super) native_requests: NativeRequests<'a>,
}

/// The program of `request`: its parse is checked and analyzed, its compiler is set up, and the
/// program is emitted. The parse is dropped here, before the program finishes.
pub(super) fn emit_program<'a, 'x>(
    request: &SourceRequest<'a>,
    normalized: &'a str,
    allocator: &'x Allocator,
    mut parsing: Parsing<'x>,
    lazy: bool,
) -> Result<Emission<'a>, Vec<Diagnostic>> {
    let mut analysis = check_and_analyze(request, normalized, allocator, &mut parsing, lazy)?;
    compile_phase_boundary(CompilePhase::CodeGeneration);
    let eval_context = eval_context_for(request, allocator, &mut parsing)?;
    let mut compiler = start_compiler(
        request,
        normalized,
        &mut parsing.parsed.program,
        &mut analysis,
    );
    configure_compiler(&mut compiler, request, &mut parsing, eval_context);
    configure_names(
        &mut compiler,
        request,
        &mut analysis,
        &parsing.parsed.program,
    );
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

/// The eval context the parse of `parsing` gives its program (`eval_context_of`).
fn eval_context_for<'x>(
    request: &SourceRequest<'_>,
    allocator: &'x Allocator,
    parsing: &mut Parsing<'x>,
) -> Result<Option<EvalContext>, Vec<Diagnostic>> {
    let (wrapped_eval, ordinary_private_context) = parsing.wrapping;
    eval_context_of(
        &mut parsing.parsed.program,
        allocator,
        request.name,
        request.expected_shape,
        wrapped_eval,
        ordinary_private_context,
    )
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

/// The compiler's facts the parse settles: the declarations, the type names, the eval context,
/// and the text's source type; then its first-call plan (`plan_first_calls`).
fn configure_compiler(
    compiler: &mut Compiler<'_>,
    request: &SourceRequest<'_>,
    parsing: &mut Parsing<'_>,
    eval_context: Option<EvalContext>,
) {
    compiler.sites.data_literal = parsing.data_literal;
    compiler.script.declared_types = std::mem::take(&mut parsing.declared_types);
    compiler.type_names = parsing.type_names.take();
    compiler.eval_context = eval_context;
    compiler.script.provided_text = request.provided_text.clone();
    compiler.source_type = request.source_type;
    compiler.replays.replayable_source = request.expected_shape.replayable(
        request.private_name_overrides,
        request.annex_b_forbidden_names,
    );
    plan_first_calls(compiler, request, parsing);
    compiler.script.capture_script_completion = request.capture_script_completion;
}

/// The first-call plan of the program and its lazily parsed bodies: the streamed bodies, the
/// names they read and the positions a first-call chunk's text shifts to.
fn plan_first_calls(
    compiler: &mut Compiler<'_>,
    request: &SourceRequest<'_>,
    parsing: &mut Parsing<'_>,
) {
    let facts = &mut parsing.facts;
    compiler.first_call.plan(
        request.expected_shape,
        compiler.replays.replayable_source,
        &parsing.parsed.program,
        request.inherited_strict,
        (
            std::mem::take(&mut facts.free_names),
            std::mem::take(&mut facts.call_only_found),
        ),
    );
    compiler.lazy.streamed = std::mem::take(&mut facts.streamed);
    compiler.lazy.stream_candidates = std::mem::take(&mut facts.stream_candidates);
    compiler.lazy.checked_bodies = std::mem::take(&mut facts.checked);
    if let ParsedProgramShape::FirstCallChunk(window) = request.expected_shape {
        shift_chunk_positions(compiler, window.start());
    }
    compiler.replays.load_encoding = (compiler.replays.replayable_source
        && request.released == ReleasedRecords::Encoded)
        .then(Default::default);
}

/// Moves a first-call chunk's positions, which its text parsed alone gave, to where its
/// functions lie in the program.
fn shift_chunk_positions(compiler: &mut Compiler<'_>, delta: u32) {
    compiler.lazy.streamed = compiler
        .lazy
        .streamed
        .iter()
        .map(|SourceOffset(start)| SourceOffset(start + delta))
        .collect();
    compiler.lazy.stream_candidates = compiler
        .lazy
        .stream_candidates
        .iter()
        .map(|SourceOffset(start)| SourceOffset(start + delta))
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
    compiler.names.private_name_labels = std::mem::take(&mut analysis.private_name_labels);
    compiler.names.private_name_overrides = std::mem::take(&mut analysis.private_aliases);
    // Only an eval's caller forbids names (its lexical bindings); without one no function
    // collides, and the walk would find nothing to keep.
    if !request.annex_b_forbidden_names.is_empty() {
        compiler.script.eval_annex_b_collisions = early::annex_b_function_names(&program.body)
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
