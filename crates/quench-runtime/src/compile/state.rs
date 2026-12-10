use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SpecializationMode {
    Enabled,
    Disabled,
}

impl SpecializationMode {
    /// A program compiled at run time specializes exactly when the VM it extends does, so
    /// eval, Function and host-script code keep the inline caches of the code that made it.
    pub(super) fn of(host: &dyn AtomPrefix) -> Self {
        if host.specialized() {
            Self::Enabled
        } else {
            Self::Disabled
        }
    }
}

/// A named property access, by which past its unique sites a program shares cache sites
/// (`Compiler::name_shared_cache_site`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum NamedAccess {
    Load,
    Store,
}

/// The name-shared cache sites (`NAME_SHARED_CACHE_SITES`) by access and atom: given out
/// at load, with the next one to give, and read in a replay, which keeps the load's.
pub(super) enum NameSharedSites<'a> {
    Load {
        sites: NameSharedSiteMap,
        next: u16,
    },
    Replay(&'a NameSharedSiteMap),
    /// A first-call chunk's: the load's sites, then those its program's chunks gave out.
    Chunk(&'a NameSharedSiteMap, &'a replay::ChunkNameSites),
}

pub(super) type NameSharedSiteMap = FxHashMap<(NamedAccess, u32), u16>;

pub(super) struct Compiler<'a> {
    pub(super) source: &'a str,
    pub(super) text: &'a str,
    /// The type names the annotations of the code being compiled resolve against, where that code is a
    /// lazily parsed body or a first-call chunk: its program's saved names, shadowed by its own
    /// declarations (`with_type_names`). `None` reads the names the way the program's own code does,
    /// with its declared parameter facts applied at the end (`apply_parameters`).
    pub(super) type_names: Option<std::rc::Rc<[crate::bytecode::SavedTypeName]>>,
    /// A TypeScript checker's parameter types for this text (`typescript::checked`).
    pub(super) checked_parameters: Option<std::sync::Arc<typescript::CheckedParameters>>,
    pub(super) mode: SpecializationMode,
    pub(super) root_strict: bool,
    pub(super) eval_context: Option<EvalContext>,
    /// The script's own global lexical names, in declaration order: a nested function's read or write
    /// of one names it by that index (`LoadGlobalLexical`). Empty for a module or an eval.
    pub(super) root_lexical_atoms: std::borrow::Cow<'a, [Atom]>,
    pub(super) atoms: CompilerAtoms<'a>,
    pub(super) private_name_ids: FxHashMap<(u32, u32), u32>,
    pub(super) sites: CompileSites<'a>,
    pub(super) lazy: LazyBodyState<'a>,
    pub(super) replays: ReplayState<'a>,
    pub(super) names: NameState,
    /// Private names resolved so far (`private_name_atom`): private member access resolves
    /// through name bindings, so functions resolving one keep theirs.
    pub(super) private_name_references: u64,
    /// Resolved captured scopes keyed by (scope, enclosing chain) addresses; see `captured_names`.
    pub(super) captured_name_scopes: FxHashMap<
        (usize, Option<usize>),
        (
            std::rc::Rc<capture_scope::CaptureScope>,
            std::rc::Rc<crate::bytecode::CapturedNames>,
        ),
    >,
    /// The source starts of the function expressions whose `prototype` no program text
    /// observes (`call_only`); empty where the source was not analyzed.
    pub(super) prototype_unobservable: StartSet,
    pub(super) script: ScriptFacts,
    pub(super) constants: SiteTable<'a, Constant>,
    pub(super) functions: replay::FunctionTable<'a>,
    pub(super) errors: Vec<Diagnostic>,
    /// Each function's free names (`free_names`), which `verify_predicted_captures` checks
    /// against what the function's compilation captured.
    #[cfg(feature = "verify-replay")]
    pub(super) free_names: free_names::FreeNames,
    /// The instructions of the functions whose rewrites the load left to their first compile
    /// (`Compiler::defers_rewrites`), which bound the sites those add.
    pub(super) deferred_rewrite_code: usize,
    /// The kept functions whose rewrites wait for their first read, in id order
    /// (`Compiler::defers_kept_rewrites`); the program's `RewriteRanges::deferred`.
    pub(super) kept_rewrites: Vec<u32>,
    pub(super) scratch: CompileScratch,
    pub(super) source_type: oxc_span::SourceType,
    /// What the compilation knows of first-call stubs (`first_call`).
    pub(super) first_call: first_call::Stubs<'a>,
}

/// The site tables of the code being compiled, each numbered by the index it hands out next.
#[derive(Default)]
pub(super) struct CompileSites<'a> {
    pub(super) cache_sites: u16,
    pub(super) template_sites: u32,
    /// The name-shared cache sites (`NAME_SHARED_CACHE_SITES`) by access and atom: given out
    /// at load, with the next one to give, and read in a replay, which keeps the load's.
    pub(super) name_shared_sites: NameSharedSites<'a>,
    pub(super) constant_index: replay::ConstantIndex<'a>,
    pub(super) method_sites: SiteTable<'a, MethodSiteSpec>,
    pub(super) field_sites: SiteTable<'a, FieldSite>,
    pub(super) object_sites: SiteTable<'a, ObjectSite>,
    pub(super) regexp_literal_sites: SiteTable<'a, crate::bytecode::RegExpLiteralSite>,
    pub(super) literal_templates: SiteTable<'a, Box<[crate::bytecode::LiteralStep]>>,
    pub(super) superinstructions: SiteTable<'a, Superinstruction>,
    /// The source start of a data script's literal, which the tree holds as an empty one
    /// (`data_literal`).
    pub(super) data_literal: Option<u32>,
}

/// The lazily parsed and streamed function bodies of the load, by their source start.
#[derive(Default)]
pub(super) struct LazyBodyState<'a> {
    /// In a replay, the starts of the function bodies the load released
    /// (`ProgramReplay::lazy_bodies`), which the replay releases too (`Nesting::Recorded`).
    pub(super) lazy_bodies: StartSet,
    /// The starts of the function bodies compiled from their source parsed again, which a
    /// replay stands in the same way (`ProgramReplay::lazy_bodies`).
    pub(super) lazy_compiled: Vec<u32>,
    /// The starts of the function bodies the load's check found free of early errors
    /// (`BodyFacts::checked`), which its replay keeps (`ProgramReplay::checked_bodies`).
    pub(super) checked_bodies: Vec<u32>,
    /// The arenas lazily parsed functions are parsed again in, one per nesting of such
    /// functions, each reset and reused: an arena per function interleaved its blocks with
    /// the program's long-lived records, and the heap kept the holes between them.
    pub(super) lazy_arenas: Vec<Allocator>,
    /// The starts of the lazily parsed functions whose bodies compile as a stream of statement
    /// runs (`statement_stream`), and the body the next function compiles streams.
    pub(super) streamed: StartSet,
    pub(super) stream_candidates: StartSet,
    pub(super) body_stream: Option<statement_stream::StreamedBody>,
    /// The run of a streamed function's body this chunk compiles (`StreamRun`).
    pub(super) stream_run: Option<&'a statement_stream::StreamRun>,
}

/// What a replay of the program's functions carries over from the load.
#[derive(Default)]
pub(super) struct ReplayState<'a> {
    /// How each replayable function was compiled, with the cursors it started from.
    pub(super) replay_calls: crate::dense_map::DenseMap<(replay::TableCursors, replay::ReplayCall)>,
    /// In a replay, the function it recompiles and where the load left each function.
    pub(super) replay_target: Option<(u32, &'a [replay::TableCursors])>,
    /// In a replay, the finished program whose function it compiles.
    pub(super) replay_program: Option<&'a ResidualProgram>,
    /// Whether the program's functions compile again from their text alone.
    pub(super) replayable_source: bool,
    /// The replays of functions finished and released during the load.
    pub(super) early_replays: crate::dense_map::DenseMap<replay::FunctionReplay>,
    /// The tables' cursors once each function, its nested ones included, is compiled.
    pub(super) function_exits: replay::FunctionRecords<replay::TableCursors>,
    /// What the program-wide layout analyses read of each compiled function.
    pub(super) function_facts: replay::FunctionRecords<capture_layout::FunctionFacts>,
    /// The compile-cache records of the functions released during the load, when its
    /// program will be encoded (`ReleasedRecords::Encoded`).
    pub(super) load_encoding: Option<crate::bytecode::LoadEncoding>,
}

impl ReplayState<'_> {
    /// The replay call recorded for function `id`, which an early finish takes.
    pub(super) fn take_call(&mut self, id: u32) -> (replay::TableCursors, replay::ReplayCall) {
        self.replay_calls
            .remove(&id)
            .expect("an early-finished function has a replay call")
    }
}

/// The names a compilation binds and resolves, and the private names it resolves: capture markers,
/// deferred name bindings and resolved scopes, and the facts that reach them.
#[derive(Default)]
pub(super) struct NameState {
    /// The capture markers made so far by binding kind (`None` for a catch parameter's) and
    /// source atom (`capture_marker`).
    pub(super) capture_markers:
        FxHashMap<(Option<crate::bytecode::LexicalBindingKind>, Atom), Atom>,
    /// The captured scopes and declared names of each function's name bindings, resolved
    /// in `finish` for the functions dynamic name resolution can reach.
    pub(super) deferred_name_bindings: crate::dense_map::DenseMap<DeferredNameBindings>,
    /// Functions being compiled whose bodies may give nested functions binding sites
    /// (`early::DirectEvalFacts::binds_dynamically`). While any is open, a function finished inside
    /// it may still resolve names dynamically, so none is released early.
    pub(super) dynamic_binding_scopes: u32,
    /// The source starts of function expressions called where they are made or marked as
    /// about to run, which keep their records (`note_invoked_callee`).
    pub(super) invoked_functions: StartSet,
    pub(super) private_name_labels: FxHashMap<(u32, u32), String>,
    pub(super) private_name_overrides: crate::dense_map::DenseMap<String>,
    /// The lexical bindings of the functions being compiled (`ast::LexicalNames`).
    pub(super) lexical: ast::LexicalNames,
}

/// The facts of the script or module being compiled that its code reads: its goal, its
/// declared types and comments, and the text its caller already holds.
#[derive(Default)]
pub(super) struct ScriptFacts {
    pub(super) module_goal: bool,
    pub(super) capture_script_completion: bool,
    /// The text the caller already holds in shared storage, which the program keeps in place
    /// of a copy of `text` (`source_text::kept_or_provided`).
    pub(super) provided_text: Option<crate::bytecode::SourceText>,
    pub(super) eval_annex_b_collisions: early::AnnexBCollisions,
    /// The TypeScript declared environment its parse admitted (`typescript::admit`).
    pub(super) declared_types: crate::bytecode::DeclaredTypes,
    pub(super) source_comments: Vec<Span>,
}

/// Whether a compilation may parse a data script's literal as an empty one
/// (`data_literal`), or parses the text as it is, as after a located literal the parse did
/// not admit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DataLiterals {
    Admitted,
    Parsed,
}

/// What a compilation keeps of each record it releases during its load
/// (`Compiler::finish_early`) beside the function's header and replay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReleasedRecords {
    /// Nothing: the function compiles again from its source on its first read.
    Dropped,
    /// Its compile-cache encoding, for a program its host encodes once compiled: the
    /// encoding copies it instead of compiling every released function again (npm scenario,
    /// cold, empty cache, x86_64 callgrind: prettier 4.32 -> 2.98 G instructions, cold
    /// `import typescript` 19.7 -> 11.3 G).
    Encoded,
}

/// The compiler's tables as the derived facts of a function it finished read them
/// (`FactTables`): every function nested in it is finished too, so each it makes has its
/// record or its released header.
pub(super) struct LoadTables<'c, 'a> {
    pub(super) atoms: &'c CompilerAtoms<'a>,
    pub(super) functions: &'c replay::FunctionTable<'a>,
    pub(super) superinstructions: &'c [crate::bytecode::Superinstruction],
}

impl crate::bytecode::FactTables for LoadTables<'_, '_> {
    fn atom_name(&self, atom: usize) -> Option<&str> {
        self.atoms.get(atom)
    }

    fn function_is_arrow(&self, function: usize) -> Option<bool> {
        self.functions.is_arrow(u32::try_from(function).ok()?)
    }

    fn superinstructions(&self) -> &[crate::bytecode::Superinstruction] {
        self.superinstructions
    }
}

pub(super) type MethodSiteSpec = (Atom, u16, Vec<Register>, Option<(Atom, u16)>);

/// The name prefix of a catch parameter's capture marker (`Compiler::capture_marker`).
pub(super) const CATCH_CAPTURE_PREFIX: &str = "\0quench:catch-capture:";

/// A function's name bindings before its captured names are resolved: its direct bindings,
/// the scopes it closes over and the names it declares.
pub(super) struct DeferredNameBindings {
    /// Whether the function or one it encloses names a private member, which resolves its
    /// home through these bindings.
    pub(super) names_private_members: bool,
    pub(super) direct: Vec<crate::bytecode::EvalBinding>,
    pub(super) scopes: capture_scope::ScopeChain,
    pub(super) function_scope: Vec<Atom>,
}

#[derive(Clone, Copy)]
pub(super) enum FunctionBody<'a> {
    Statements(&'a [Statement<'a>]),
    Expression(&'a Expression<'a>),
}

#[derive(Default)]
pub(super) struct FunctionOptions<'a> {
    pub(super) defaults: Option<&'a FormalParameters<'a>>,
    pub(super) directive_completion: Option<&'a StringLiteral<'a>>,
    pub(super) source_span: Option<crate::bytecode::SourceSpan>,
    pub(super) name_binding: Option<Atom>,
    pub(super) async_function: bool,
    pub(super) generator: bool,
    pub(super) class_constructor: bool,
    pub(super) derived_constructor: bool,
    pub(super) non_constructible: bool,
    /// `Function::prototype_unobservable`.
    pub(super) prototype_unobservable: bool,
    pub(super) class_initializer: bool,
    pub(super) instance_fields: Option<&'a [ClassField<'a>]>,
    pub(super) instance_private_methods: Option<&'a [Atom]>,
    pub(super) super_static: bool,
    pub(super) super_home: bool,
    pub(super) super_home_atom: Option<Atom>,
    pub(super) rest_override: bool,
    pub(super) implicit_body: Option<first_call::ImplicitBody>,
    pub(super) strict: bool,
    pub(super) with_depth: u16,
}

#[derive(Clone, Copy)]
pub(super) enum ClassField<'a> {
    Property(&'a PropertyDefinition<'a>),
    AutoAccessor {
        accessor: &'a AccessorProperty<'a>,
        backing: Atom,
    },
}

/// A constant's identity for deduplication, borrowed from it: numbers by their bits, so
/// `-0` and each NaN payload stay distinct.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum ConstantKey<'a> {
    Number(u64),
    WasmBits64(u64),
    WasmV128(&'a [u8; crate::wasm::V128_BYTES]),
    String(&'a str),
    StringUnits(&'a [u16]),
    BigInt(&'a num_bigint::BigInt),
    Boolean(bool),
    Null,
    Undefined,
}

impl<'a> From<&'a Constant> for ConstantKey<'a> {
    fn from(value: &'a Constant) -> Self {
        match value {
            Constant::Number(value) => Self::Number(value.to_bits()),
            Constant::WasmBits64(bits) => Self::WasmBits64(*bits),
            Constant::WasmV128(bits) => Self::WasmV128(bits),
            Constant::String(value) => Self::String(value),
            Constant::StringUnits(value) => Self::StringUnits(value),
            Constant::BigInt(value) => Self::BigInt(value),
            Constant::Boolean(value) => Self::Boolean(*value),
            Constant::Null => Self::Null,
            Constant::Undefined => Self::Undefined,
        }
    }
}

/// A set of source starts (byte offsets of functions), kept sorted: membership is a binary
/// search, and iteration is ascending.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct StartSet(Vec<u32>);

impl StartSet {
    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(super) fn contains(&self, start: u32) -> bool {
        self.0.binary_search(&start).is_ok()
    }

    /// The starts, ascending.
    pub(super) fn iter(&self) -> impl Iterator<Item = u32> + '_ {
        self.0.iter().copied()
    }

    /// Adds `start`; whether it was absent.
    pub(super) fn insert(&mut self, start: u32) -> bool {
        match self.0.binary_search(&start) {
            Ok(_) => false,
            Err(slot) => {
                self.0.insert(slot, start);
                true
            }
        }
    }

    /// Removes `start`; whether it was present.
    pub(super) fn remove(&mut self, start: u32) -> bool {
        match self.0.binary_search(&start) {
            Ok(slot) => {
                self.0.remove(slot);
                true
            }
            Err(_) => false,
        }
    }
}

impl Extend<u32> for StartSet {
    fn extend<I: IntoIterator<Item = u32>>(&mut self, starts: I) {
        self.0.extend(starts);
        self.0.sort_unstable();
        self.0.dedup();
    }
}

impl FromIterator<u32> for StartSet {
    fn from_iter<I: IntoIterator<Item = u32>>(starts: I) -> Self {
        let mut set = Self::default();
        set.extend(starts);
        set
    }
}

impl IntoIterator for StartSet {
    type Item = u32;
    type IntoIter = std::vec::IntoIter<u32>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter()
    }
}

/// The set of `atoms`, one bit per atom index.
pub(super) fn atom_set(atoms: impl IntoIterator<Item = Atom>) -> crate::bitset::BitSet {
    let mut set = crate::bitset::BitSet::default();
    atoms.into_iter().for_each(|atom| {
        set.insert_growing(atom as usize);
    });
    set
}

/// Keeps the atoms of `set` that `keep` accepts.
pub(super) fn retain_atoms(set: &mut crate::bitset::BitSet, mut keep: impl FnMut(Atom) -> bool) {
    let dropped: Vec<usize> = set.iter().filter(|&index| !keep(index as Atom)).collect();
    dropped.into_iter().for_each(|index| set.remove(index));
}
