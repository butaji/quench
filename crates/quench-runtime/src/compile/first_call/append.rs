//! A first-call chunk compiled into the program of its stub, after the program's own
//! functions and table entries, instead of as a program of its own: a call between the chunk's
//! functions and the program's is a call within one program (`ChunkDelta`).
//!
//! The chunk compiles against tables that begin at the program's lengths (`SiteTable::Delta`,
//! `FunctionTable::Chunk`), so every index it emits is the index its entry takes once the
//! program appends it, and reads the program's entries below them. Its function's parent is
//! the stub's, and a nested stub's free names resolve through the scopes the stub kept
//! (`FirstCallScopes`). The finishing passes run over the chunk's functions alone: the
//! program's were laid out at its load, and the chunk's captures of them are those the stub's
//! free names predicted. A chunk whose names resolve dynamically, or that makes a private name
//! or a tagged template, whose identities the program numbers as a whole, compiles as a
//! program of its own (`Vm::call_first_chunk`).
use super::*;
use crate::bytecode::{ChunkDelta, TableLengths};
use replay::{
    ConstantIndex, FunctionRecords, FunctionTable, constant_hashes, wrapped_arrow_function,
    wrapped_function,
};

/// The home binding of a class method's chunk, which reads no `super` through it.
const OBJECT_HOME: &str = "\0quench:object-home:chunk";

impl Engine {
    /// The chunk of stub `function` of `program`, compiled to follow `program`'s tables, or
    /// `None` when it compiles as a program of its own.
    pub(crate) fn append_first_call_chunk(
        program: &ResidualProgram,
        function: u32,
        atom_prefix: &dyn AtomPrefix,
    ) -> Option<ChunkDelta> {
        super::super::source_routes::routes()
            .and_then(|routes| (routes.append_first_call_chunk)(program, function, atom_prefix))
    }

    pub(crate) fn append_first_call_chunk_source<'a>(
        program: &'a ResidualProgram,
        function: u32,
        atom_prefix: &'a dyn AtomPrefix,
    ) -> Option<ChunkDelta> {
        // Without the front end a stub's chunk does not compile (`Engine::specialize*` refuses too).
        if !cfg!(feature = "source") {
            return None;
        }
        let source = program.source.as_ref().filter(|source| source.base == 0)?;
        let replay = program.replay.as_deref()?;
        let header = program.functions.get(function as usize)?.header();
        let span = header.source_span?;
        let chunk = ChunkText::of(source, span, super::stub_is_method(&header))?;
        let window = first_call_window(program, function, span, source, chunk.start, None);
        let allocator = lazy_bodies::sized_arena(&chunk.text);
        let appended = parse_appended(
            &allocator,
            &window,
            &chunk,
            span.start,
            replay.direct_stubs,
            source.typescript,
        )?;
        compile_appended(program, &window, &chunk, &header, atom_prefix, appended)
    }
}

/// A first-call chunk parsed to be appended: its parse, the free names it found for the stub's
/// nested functions (`nested`), and the declarations its parse admitted.
struct ParsedChunk<'a> {
    parsed: oxc_parser::ParserReturn<'a>,
    free_names: FreeNames,
    nested: bool,
    admitted: crate::bytecode::DeclaredTypes,
}

/// The chunk's text parsed for appending (`parse_text`), with its nested functions' free names
/// collected where `nested`. A chunk that declares compiles as a program of its own
/// (`Vm::call_first_chunk`): an appended chunk has no room in the program for its declarations,
/// so `None`.
fn parse_appended<'a>(
    allocator: &'a oxc_allocator::Allocator,
    window: &ChunkWindow<'_>,
    chunk: &'a ChunkText<'_>,
    function_start: u32,
    nested: bool,
    typescript: bool,
) -> Option<ParsedChunk<'a>> {
    let mut free_names = FreeNames::default();
    let mut admitted = crate::bytecode::DeclaredTypes {
        type_names: window.saved_names(),
        ..Default::default()
    };
    let parsed = parse_text(
        allocator,
        window,
        chunk,
        function_start,
        nested.then_some(&mut free_names),
        typescript,
        &mut admitted,
    );
    // What the chunk's admission declared, at the chunk's positions.
    admitted.shift(chunk.start);
    (!admitted.has_declarations()).then_some(ParsedChunk {
        parsed,
        free_names,
        nested,
        admitted,
    })
}

impl ParsedChunk<'_> {
    /// Gives `compiler`, the chunk's compiler, the declarations, facts and free names of the parse.
    fn settle(
        &mut self,
        compiler: &mut Compiler<'_>,
        declared: crate::bytecode::DeclaredTypes,
        prototype_unobservable: StartSet,
        typescript: bool,
    ) {
        compiler.script.declared_types = declared;
        compiler.type_names.clone_from(&self.admitted.type_names);
        compiler.prototype_unobservable = prototype_unobservable;
        compiler.script.source_comments = self
            .parsed
            .program
            .comments
            .iter()
            .map(|comment| comment.span)
            .collect();
        compiler.source_type = SourceType::script().with_typescript(typescript);
        compiler.first_call.free_names = std::mem::take(&mut self.free_names);
        compiler.first_call.nested_allowed = self.nested;
        compiler.first_call.direct = self.nested;
    }
}

/// Compiles the parsed chunk `appended` into the tables of `program`, its function's `header`,
/// or `None` when it compiles as a program of its own (`finish_chunk`).
fn compile_appended(
    program: &ResidualProgram,
    window: &ChunkWindow<'_>,
    chunk: &ChunkText<'_>,
    header: &crate::bytecode::FunctionHeader,
    atom_prefix: &dyn AtomPrefix,
    mut appended: ParsedChunk<'_>,
) -> Option<ChunkDelta> {
    let replay = program.replay.as_deref()?;
    let name = program.source_name.as_str();
    let method = super::stub_is_method(header);
    let mut prototype_unobservable = chunk_analysis(
        &appended.parsed,
        name,
        appended
            .nested
            .then_some((&chunk.text, usize::from(!header.kind.is_arrow() && !method))),
        window.checked(),
    )?;
    let declared = window.declared();
    let mut compiler = window.compiler(
        name,
        SpecializationMode::of(atom_prefix),
        atom_prefix,
        &mut appended.parsed.program,
        Default::default(),
        &mut Default::default(),
        &mut prototype_unobservable,
    );
    appended.settle(
        &mut compiler,
        declared,
        prototype_unobservable,
        window.source.typescript,
    );
    compiler.follow(program, replay);
    finish_appended(compiler, program, &appended.parsed.program, header, method)
}

/// Compiles the placed `parsed` chunk as its function's `header` and finishes it (`finish_chunk`),
/// or `None` when it does not compile as the function alone.
fn finish_appended(
    mut compiler: Compiler<'_>,
    program: &ResidualProgram,
    parsed: &oxc_ast::ast::Program<'_>,
    header: &crate::bytecode::FunctionHeader,
    method: bool,
) -> Option<ChunkDelta> {
    let base = program.table_lengths();
    (compiler.compile_chunk(parsed, header, method)? == base.functions as u32).then_some(())?;
    compiler.finish_chunk(base)
}

/// The method, getter or setter a class method's first-call chunk text is, as the one
/// property of an object literal (`first_call::ChunkText::of`): its span and function.
fn chunk_object_method<'s, 'a>(
    program: &'s oxc_ast::ast::Program<'a>,
) -> Option<(oxc_span::Span, &'s oxc_ast::ast::Function<'a>)> {
    let oxc_ast::ast::Expression::ObjectExpression(object) =
        replay::single_expression(program.body.as_slice())?
    else {
        return None;
    };
    let [oxc_ast::ast::ObjectPropertyKind::ObjectProperty(property)] = object.properties.as_slice()
    else {
        return None;
    };
    let oxc_ast::ast::Expression::FunctionExpression(function) = &property.value else {
        return None;
    };
    (property.method || property.kind != oxc_ast::ast::PropertyKind::Init)
        .then_some((property.span, function))
}

/// The chunk's `text`, a function's source at `function_start` in the program's, parsed: whole,
/// or with the bodies inside the function skimmed where they may compile on first call too
/// (`free_names`, given for them).
fn parse_text<'a>(
    allocator: &'a oxc_allocator::Allocator,
    window: &ChunkWindow<'_>,
    chunk: &'a ChunkText<'_>,
    function_start: u32,
    free_names: Option<&mut FreeNames>,
    typescript: bool,
    declared: &mut crate::bytecode::DeclaredTypes,
) -> oxc_parser::ParserReturn<'a> {
    let goal = SourceType::script().with_typescript(typescript);
    let Some(free_names) = free_names else {
        return lazy_bodies::parse(
            allocator,
            &chunk.text,
            goal,
            None,
            None,
            None,
            false,
            false,
            crate::compile::annex_b_targets::Recognize::No,
            None,
            Some(declared),
        );
    };
    let strict = window.outer.is_some_and(|(_, scopes)| scopes.strict());
    lazy_bodies::parse_chunk(
        allocator,
        &chunk.text,
        function_start - chunk.start,
        chunk.start,
        strict,
        free_names,
        typescript,
        declared,
    )
}

/// What the analysis of the chunk's text, a function alone, finds: its private names, which
/// a chunk appended to a program makes none of, and the function expressions whose `prototype`
/// nothing observes. `None` where the text does not check alone. A text the load's skim decided
/// (`skimmed`, with the `function` keywords its own function spells) has no early error left
/// to find, and no private name or function expression to analyze unless it names one. A
/// function the load checked (`checked`) has its early errors found already, so the analysis
/// builds its facts without checking them again.
fn chunk_analysis(
    parsed: &oxc_parser::ParserReturn<'_>,
    name: &str,
    skimmed: Option<(&str, usize)>,
    checked: bool,
) -> Option<StartSet> {
    if !chunk_parses_alone(parsed, skimmed.is_some()) {
        return None;
    }
    if skimmed
        .is_some_and(|(text, own)| !text.contains('#') && text.matches("function").count() <= own)
    {
        return Some(StartSet::default());
    }
    let semantic = semantic_stats::checked_semantic(&parsed.program, name, checked).ok()?;
    let private_name_ids = private_name_ids(&semantic.semantic);
    let unobservable = call_only::prototype_unobservable_functions(
        &semantic.semantic,
        &parsed.program,
        &Default::default(),
    );
    private_name_ids.is_empty().then_some(unobservable)
}

/// Whether the chunk's text, a function alone, parsed and checked as a script; the early errors
/// of the program's analysis are the load's where the load `skimmed` it.
fn chunk_parses_alone(parsed: &oxc_parser::ParserReturn<'_>, skimmed: bool) -> bool {
    if parsed.stack_exhausted || !parsed.diagnostics.is_empty() {
        return false;
    }
    let found = crate::compile::checks::walk(
        &parsed.program,
        crate::compile::checks::Passes {
            depth: true,
            targets: parsed.has_call_assignment_targets,
            ..Default::default()
        },
    );
    !found.stack_exhausted
        && early::regexp_early_error(parsed).is_none()
        && found.invalid_target.is_none()
        && (skimmed
            || early::program_early_errors(&parsed.program, false)
                .1
                .is_empty())
}

impl<'a> Compiler<'a> {
    /// Makes the tables this compiler fills follow `program`'s, whose entries it reads.
    fn follow(&mut self, program: &'a ResidualProgram, replay: &'a replay::ProgramReplay) {
        let base = program.table_lengths();
        let first = base.functions as u32;
        self.functions = FunctionTable::chunk(&program.functions);
        self.replays.function_exits = FunctionRecords::from_base(first);
        self.replays.function_facts = FunctionRecords::from_base(first);
        self.constants = SiteTable::delta(&program.constants, base.constants);
        self.sites.constant_index = ConstantIndex::delta(
            replay
                .views
                .constants
                .get_or_init(|| constant_hashes(&program.constants)),
            &program.constants,
        );
        // The program keeps its method sites flattened, which the chunk reads none of.
        self.sites.method_sites = SiteTable::delta(&[], base.method_sites);
        self.sites.field_sites = SiteTable::delta(&program.field_sites, base.field_sites);
        self.sites.object_sites = SiteTable::delta(&program.object_sites, base.object_sites);
        self.sites.regexp_literal_sites =
            SiteTable::delta(&program.regexp_literal_sites, base.regexp_literal_sites);
        self.sites.literal_templates =
            SiteTable::delta(&program.literal_templates, base.literal_templates);
        self.sites.superinstructions =
            SiteTable::delta(&program.superinstructions, base.superinstructions);
        self.sites.cache_sites = base.sites;
        self.sites.name_shared_sites =
            NameSharedSites::Chunk(&replay.name_shared_sites, &replay.chunk_name_sites);
    }

    /// `node`, the chunk's function, compiled as its stub's: a function of the stub's parent,
    /// which resolves every name the stub's scopes do not bind in the global environment.
    fn compile_chunk_function(&mut self, node: &oxc_ast::ast::Function<'_>, parent: u32) -> u32 {
        let expression = node.is_expression();
        let context = replay::PlainFunctionContext {
            expression,
            default_export: false,
            scopes: capture_scope::ScopeChain::new(Vec::new()),
            parent,
            with_depth: 0,
            inherited_strict: false,
            prototype_unobservable: expression
                && self.prototype_unobservable.contains(node.span.start),
        };
        self.compile_plain_function(node, context)
    }

    /// The chunk's function, `program` alone, compiled as its stub's (`header`): an arrow's, a
    /// class `method`'s or a plain function's.
    fn compile_chunk(
        &mut self,
        program: &oxc_ast::ast::Program<'_>,
        header: &crate::bytecode::FunctionHeader,
        method: bool,
    ) -> Option<u32> {
        let parent = header.parent?;
        Some(if header.kind.is_arrow() {
            self.compile_chunk_arrow(wrapped_arrow_function(program)?, parent)
        } else if method {
            self.compile_chunk_method(chunk_object_method(program)?, parent)
        } else {
            self.compile_chunk_function(wrapped_function(program)?, parent)
        })
    }

    /// `property`, the one method of the object literal a class method's chunk text wraps it in
    /// (`ChunkText::of`), compiled as its stub's: as the chunk compiled as a program of its own
    /// compiles it, a method whose body reads no `super` (the skim takes no other).
    fn compile_chunk_method(
        &mut self,
        (span, function): (oxc_span::Span, &oxc_ast::ast::Function<'_>),
        parent: u32,
    ) -> u32 {
        let home_atom = self.atom(OBJECT_HOME);
        let context = replay::ObjectMethodContext {
            property_span: span,
            home_atom,
            scopes: capture_scope::ScopeChain::new(Vec::new()),
            parent,
            with_depth: 0,
            inherited_strict: false,
        };
        self.compile_replayable_object_method(function, context)
    }

    /// The chunk compiled, as the tables it adds after `base`: its functions finish unlowered,
    /// their rewrites left to their first reads as an eval program's are
    /// (`defers_kept_rewrites`).
    fn finish_chunk(mut self, base: TableLengths) -> Option<ChunkDelta> {
        let first = base.functions as u32;
        let private_members = self
            .names
            .deferred_name_bindings
            .values()
            .any(|deferred| deferred.names_private_members);
        if !self.errors.is_empty() || self.sites.template_sites != 0 || private_members {
            return None;
        }
        let functions = self.lay_out_chunk(first)?;
        let (mut method_sites, method_arguments) =
            Self::flatten_method_sites(self.sites.method_sites.into_vec());
        for site in &mut method_sites {
            site.argument_start += base.method_arguments as u32;
        }
        Some(ChunkDelta {
            base,
            first_atom: self.atoms.prefix_len(),
            atoms: self.atoms.table(),
            functions: functions.into_iter().map(FunctionSlot::unlowered).collect(),
            constants: self.constants.into_vec(),
            method_sites,
            method_arguments,
            field_sites: self.sites.field_sites.into_vec(),
            object_sites: self.sites.object_sites.into_vec(),
            regexp_literal_sites: self.sites.regexp_literal_sites.into_vec(),
            literal_templates: self.sites.literal_templates.into_vec(),
            stubs: std::mem::take(&mut self.first_call.nested),
            sites: self.sites.cache_sites,
        })
    }

    /// The chunk's records with their activations laid out over the functions of the chunk
    /// alone, or `None` where a name of the chunk resolves dynamically.
    fn lay_out_chunk(&mut self, first: u32) -> Option<Vec<BcFunction>> {
        let mut functions = self.chunk_records()?;
        let mut facts = std::mem::take(&mut self.replays.function_facts).into_vec();
        for fact in &mut facts {
            fact.parent = fact.parent.and_then(|parent| parent.checked_sub(first));
        }
        let dynamic = capture_layout::dynamic_name_resolution(&facts);
        if !capture_layout::dynamic_name_scopes(&facts, &dynamic).is_empty() {
            return None;
        }
        let layouts = capture_layout::inputs(&facts, &dynamic, |at| {
            capture_layout::mapped_arguments(&functions[at])
        });
        for (at, function) in functions.iter_mut().enumerate() {
            capture_layout::apply_function(
                function,
                (first as usize) + at,
                &layouts[at],
                &self.atoms,
            );
            self.settle_dispatch_only(function);
            function.shrink_to_fit();
        }
        Some(functions)
    }

    /// The records of the functions the chunk made, none released.
    fn chunk_records(&mut self) -> Option<Vec<BcFunction>> {
        std::mem::take(&mut self.functions)
            .into_entries()
            .ok()?
            .into_iter()
            .map(|entry| match entry {
                replay::FunctionEntry::Compiled(function) => Some(*function),
                replay::FunctionEntry::Released(_) => None,
            })
            .collect()
    }
}
