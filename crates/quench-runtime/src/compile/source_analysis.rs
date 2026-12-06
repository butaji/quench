//! The semantic analysis of a parsed source (`CompilePhase::Analysis`): the private names, the
//! functions no text observes the prototype of, the imports the types elide, and the facts a
//! lazily parsed program's bodies add.

use super::source_parse::SourceRequest;
use super::*;

/// The native source requests a program's analysis makes, with the set they join once it
/// compiles.
pub(super) type NativeRequests<'r> = Option<(
    &'r std::cell::RefCell<std::collections::BTreeSet<NativeSourceKey>>,
    Vec<NativeSourceKey>,
)>;

/// What the semantic analysis leaves for the code generator (`analyze_program`).
#[cfg_attr(not(feature = "source"), allow(dead_code))]
pub(super) struct Analysis<'r> {
    pub(super) private_name_ids: FxHashMap<(u32, u32), u32>,
    pub(super) private_name_labels: FxHashMap<(u32, u32), String>,
    pub(super) prototype_unobservable: FxHashSet<SourceOffset>,
    pub(super) private_aliases: crate::dense_map::DenseMap<String>,
    pub(super) native_requests: NativeRequests<'r>,
    #[cfg(feature = "verify-replay")]
    pub(super) free_names: free_names::FreeNames,
}

/// The semantic analysis of the parsed program: the private names, the functions whose
/// prototypes no text observes, and the imports the types elide. A lazily parsed program's
/// facts join them.
pub(super) fn analyze_program<'a, 'r>(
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
    let (mut analysis, type_only_imports) =
        analyze_semantics(request, &parsed.program, &semantic, facts, wrapped_eval);
    drop(semantic);
    elide_imports(
        parsed,
        inherited_directive,
        &type_only_imports,
        declared_types,
    );
    if lazy {
        analysis.absorb_lazy_facts(request.name, parsed, facts)?;
    }
    Ok(analysis)
}

/// The analysis facts of a checked program's semantics, with the imports only its types use.
fn analyze_semantics<'r>(
    request: &SourceRequest<'r>,
    program: &Program<'_>,
    semantic: &oxc_semantic::SemanticBuilderReturn<'_>,
    facts: &lazy_bodies::BodyFacts,
    wrapped_eval: bool,
) -> (Analysis<'r>, Vec<Span>) {
    let private_name_ids = private_name_ids(&semantic.semantic);
    let private_name_labels = private_name_labels(&semantic.semantic);
    let prototype_unobservable = call_only::prototype_unobservable_functions(
        &semantic.semantic,
        program,
        &Default::default(),
    );
    #[cfg(feature = "verify-replay")]
    let free_names = free_names::free_names(&semantic.semantic, program);
    let inherited = wrapped_eval.then(|| inherited_class_private_ids(program, &private_name_ids));
    let private_aliases = private_name_aliases(
        request.private_name_overrides,
        &private_name_ids,
        &private_name_labels,
        inherited.as_ref(),
    );
    let native_requests = native_requests_of(request, program, semantic);
    let type_only_imports = module_type_only_imports(request, program, semantic, facts);
    let analysis = Analysis {
        private_name_ids,
        private_name_labels,
        prototype_unobservable,
        private_aliases,
        native_requests,
        #[cfg(feature = "verify-replay")]
        free_names,
    };
    (analysis, type_only_imports)
}

impl Analysis<'_> {
    /// Absorbs a lazily parsed program's facts, as its bodies were released
    /// (`lazy_bodies::BodyFacts::check`): its private names join the program's, numbered on
    /// from its last; its native requests join the set; its prototypes no text observes join
    /// the set.
    fn absorb_lazy_facts(
        &mut self,
        name: &str,
        parsed: &oxc_parser::ParserReturn<'_>,
        facts: &mut lazy_bodies::BodyFacts,
    ) -> Result<(), Vec<Diagnostic>> {
        if facts.failed || parsed.lazy_methods_kept {
            return Err(vec![Diagnostic::unsupported(
                name,
                "SyntaxError: a lazily parsed function body does not check alone",
            )]);
        }
        let first_private_id = self.private_name_ids.values().max().map_or(0, |id| id + 1);
        if let Some((_, requests)) = std::mem::take(&mut facts.native_source_requests)
            && let Some((_, pending)) = &mut self.native_requests
        {
            pending.extend(requests);
        }
        self.private_name_ids.extend(
            std::mem::take(&mut facts.private_name_ids)
                .into_iter()
                .map(|(span, id)| (span, first_private_id + id)),
        );
        self.private_name_labels
            .extend(std::mem::take(&mut facts.private_name_labels));
        self.prototype_unobservable
            .extend(std::mem::take(&mut facts.prototype_unobservable));
        Ok(())
    }
}

/// Drops the directive the inherited strictness added, then elides the imports only types use.
fn elide_imports(
    parsed: &mut oxc_parser::ParserReturn<'_>,
    inherited_directive: bool,
    type_only_imports: &[Span],
    declared_types: &mut crate::bytecode::DeclaredTypes,
) {
    parsed
        .program
        .directives
        .drain(..usize::from(inherited_directive));
    typescript::elide_type_only_imports(&mut parsed.program, type_only_imports, declared_types);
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
) -> crate::bitset::BitSet {
    let mut ids = crate::bitset::BitSet::new(private_name_ids.len());
    if let [Statement::ExpressionStatement(statement)] = program.body.as_slice()
        && let Expression::ClassExpression(class) = statement.expression.without_parentheses()
    {
        for element in &class.body.body {
            if let ClassElement::PropertyDefinition(field) = element {
                let span = field.key.span();
                if let Some(id) = private_name_ids.get(&(span.start, span.end)) {
                    ids.insert(*id as usize);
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
    inherited: Option<&crate::bitset::BitSet>,
) -> crate::dense_map::DenseMap<String> {
    private_name_ids
        .iter()
        .filter_map(|(span, id)| {
            if inherited.is_some_and(|ids| !ids.contains(*id as usize)) {
                return None;
            }
            let label = private_name_labels.get(span)?;
            let (_, identity) = overrides.iter().find(|(name, _)| name == label)?;
            Some((*id, identity.clone()))
        })
        .collect()
}
