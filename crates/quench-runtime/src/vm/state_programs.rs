//! Program store, cache contexts and eval state of a Vm.

use super::*;

/// Loaded programs, their cache layouts and contexts, module resolutions, and eval state.
#[quench_macros::test_visible]
pub struct ProgramState {
    pub programs: ProgramStore,
    pub(super) program_cache_layouts: Vec<ProgramCacheLayout>,
    /// The cache-site ranges of reclaimed programs, by their site counts, which the next
    /// program with the same counts takes over (`append_cache_layout`): a loop of `eval` or
    /// `new Function` makes programs alike, and each had appended ranges that never shrink.
    pub(super) free_cache_layouts:
        FxHashMap<crate::bytecode::CacheSiteCounts, Vec<ProgramCacheLayout>>,
    /// The module the host resolved each (referrer, specifier) of a static request to since
    /// the last collection (`Vm::resolve_module_request`). The graph's passes (collection,
    /// pending dependencies, instantiation, evaluation) resolve each request again, and each
    /// resolution read the file and its package scope anew: 3,824 resolutions of 863
    /// requests, 19% of the date-fns npm scenario. A host must load the same module for the
    /// same (referrer, specifier) each time (ECMA-262 HostLoadImportedModule), as Node's
    /// module map does; a collection drops the sources held here.
    pub(super) resolved_module_requests:
        rustc_hash::FxHashMap<(String, String), crate::host::ModuleSource>,
    /// The name of the module each (referrer, specifier) resolved to, kept across collections
    /// (`Vm::resolved_module_name`): binding a loaded module's imports needs only its record's
    /// name, and resolving it again after a collection read its file anew. typescript.js
    /// (9 MB) imported from an ES module was read and wrapped again at the run's peak.
    pub(super) resolved_module_names: rustc_hash::FxHashMap<(String, String), String>,
    /// The active program's context (`program_contexts`), kept by `set_active_program`: its
    /// cache layout and constants are one load from it.
    pub(super) active_context: *const ProgramContext,
    /// Each program's context by its index (`program_context`), derived on its first use.
    pub(super) program_contexts: Vec<Box<ProgramContext>>,
    /// The context active before any program is, which `active_context` names until then.
    pub(super) idle_context: Box<ProgramContext>,
    /// The active program's field cache entries (`CacheSiteTable::entries_from` of its
    /// `field_base`), re-derived by `refresh_active_field_entries` whenever the active program
    /// changes or the table grows: a site's entry is then one load from it.
    pub(super) active_field_entries: *const <FieldCache as site_table::SiteEntry>::Stored,
    pub active_program: ProgramId,
    /// The VM's invalidation counters (`cache_epochs`): the collection count caches key on, and
    /// the field cache table's moves (`CacheEpochs::field_entries`), which a run that kept a
    /// pointer into the table across code that may install a program compares.
    pub cache_epochs: cache_epochs::CacheEpochs,
    pub direct_eval: bool,
    /// The direct evals running above lane activations (`var_owner::EvalCaller`), innermost last.
    pub eval_callers: Vec<EvalCaller>,
    pub(super) direct_eval_var_program: Option<ProgramId>,
    pub parameter_eval: bool,
    pub(super) eval_script_context: bool,
    pub(super) deferred_dependency_batch: bool,
    /// The Function-constructor programs this VM may still offer the host's compile cache
    /// (`DYNAMIC_FUNCTIONS_KEPT`).
    pub(super) dynamic_functions_to_keep: u16,
}

impl ProgramState {
    pub(super) fn new() -> Self {
        Self {
            programs: ProgramStore::default(),
            program_cache_layouts: Vec::new(),
            free_cache_layouts: FxHashMap::default(),
            resolved_module_requests: Default::default(),
            resolved_module_names: Default::default(),
            active_context: std::ptr::null(),
            program_contexts: Vec::new(),
            idle_context: Box::new(ProgramContext::idle()),
            active_field_entries: std::ptr::null(),
            active_program: ProgramId::MAIN,
            cache_epochs: Default::default(),
            direct_eval: false,
            eval_callers: Vec::new(),
            direct_eval_var_program: None,
            parameter_eval: false,
            eval_script_context: false,
            deferred_dependency_batch: false,
            dynamic_functions_to_keep: super::error::DYNAMIC_FUNCTIONS_KEPT,
        }
    }
}
