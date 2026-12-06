//! The `quench_runtime::Host` hooks of the Node host: the job and promise lifecycle, the
//! collection and compilation boundaries, compiled programs, modules and bootstrap.

use super::bootstrap_globals::{install_event_emitter, install_gc_global};
use super::catalog::{global_operations, BESIDE_OPERATIONS, OPERATION_DESCRIPTORS, OPERATION_ROWS};
use super::*;
use crate::modules::js::node_state;
use quench_runtime::{HostCallback, HostFunctionDescriptor, SystemHost};

impl quench_runtime::Host for NodeHost {
    fn observes_promise_lifecycle(&self) -> bool {
        self.shared_state.borrow().async_hooks.tracks_promises()
    }

    /// A job boundary prunes tracked Promise resources and runs before/after hooks; with
    /// no Promise tracked and no hook tracking them, it does neither
    /// (`async_hooks_shared_vm::promise_job_boundary`).
    fn observes_promise_job_boundaries(&self) -> bool {
        self.shared_state
            .borrow()
            .async_hooks
            .observes_job_boundaries()
    }

    /// A collection boundary's releases (`resident_pages::release_at_collection`): under
    /// memory-first the code a run touched and the system allocator's free pages leave at
    /// every boundary; the default keeps the code, which the run executes again right after,
    /// and paces the system allocator's trim. Under every policy the small-object allocator's
    /// empty pages leave too, past what its recent intervals took, at most once per its purge
    /// delay (`quench_alloc::release_empty_pages`): a server's collections empty pages of every
    /// phase's short-lived objects, which otherwise stayed resident beside the heap's next
    /// peak (board load, glibc production, same host, 3 runs each, 2026-10-27, final peak
    /// RSS: fastify 41.7-45.3 -> 39.4-40.8 MB, hono 43.0-49.4 -> 38.4-41.1 MB, throughput
    /// within noise). Every policy counts the collection for the release before output
    /// (`resident_pages::note_collection`).
    fn at_collection_boundary(&mut self, policy: quench_runtime::MemoryPolicy) {
        crate::host::resident_pages::release_at_collection(policy.returns_pages_at_collections());
        quench_alloc::release_empty_pages();
        crate::host::resident_pages::note_collection();
    }

    fn after_collection(context: &mut quench_runtime::CollectionContext<'_>) {
        let shared = node_state(context);
        let hooks: Vec<_> = shared.borrow().armed_hooks().collect();
        for hooks in hooks {
            (hooks.prune_at_collection)(context);
        }
    }

    /// The pages the program touched leave the resident set before the code generator's join
    /// it, as compiling a module's bytecode does (`compile_wasm`): loading, linking and
    /// instantiating a WebAssembly module, or the interpreter and the builtins a JavaScript
    /// program ran. A JavaScript compile is the peak of a short numeric program (V8-v7
    /// NavierStokes `--jit` under MemoryFirst, plain x86_64 build, 2026-10-22: max RSS
    /// 10.84-10.94 -> 8.80-8.89 MB, Score within noise).
    fn before_native_compilation(&mut self) {
        crate::host::resident_pages::at_native_compilation(
            crate::host::resident_pages::NativeCompilation::Before,
        );
    }

    /// The code generator's pages, and the allocator's pages its scratch memory freed, leave
    /// the resident set before the program runs on (V8-v7 Crypto `--jit` under MemoryFirst,
    /// plain x86_64 build, 2026-10-22: max RSS 6.82-6.84 -> 5.91 MB with the release before).
    fn after_native_compilation(&mut self) {
        crate::host::resident_pages::at_native_compilation(
            crate::host::resident_pages::NativeCompilation::After,
        );
    }

    /// Snapshots and compile-cache entries are tracked read-only mappings
    /// (`startup_snapshot::load_or_schedule`, `CacheEntry::load`).
    fn kept_bytes_read(bytes: &[u8]) {
        crate::host::resident_pages::release_tracked_bytes(bytes);
    }

    #[cfg(feature = "native-execution")]
    fn kept_native_program(
        &mut self,
        name: &str,
        parts: &[&str],
    ) -> Result<Option<quench_runtime::NativeJsProgram>, quench_runtime::NativeSourceError> {
        match self.native_program_resolver.as_mut() {
            Some(resolve) => resolve(name, parts),
            None => Ok(None),
        }
    }

    fn kept_compiled_program(
        &mut self,
        name: &str,
        parts: &[&str],
    ) -> Option<quench_runtime::KeptBytes> {
        crate::host::resident_pages::release_at_module_load();
        self.compile_cache.entry(name, parts)?.load()
    }
    fn keeps_compiled_programs(&self) -> bool {
        self.compile_cache.directory().is_some()
    }
    fn keep_compiled_program(&mut self, name: &str, parts: &[&str], bytes: &[u8]) {
        if let Some(entry) = self.compile_cache.entry(name, parts) {
            entry.store(bytes);
        }
        crate::host::resident_pages::after_program_kept();
    }
    /// A decoded program after bootstrap (the entry and its modules, a builtin or library
    /// module loaded on first use) releases what loading it touched, as its compilation would
    /// have at its phase boundary: with the compile cache warm, a run otherwise reaches no
    /// release between bootstrap and its first collection (CoreMark as a Wasm ES module,
    /// static x86_64 unbolted, 2026-10-21: max RSS 4404 -> 3412 KiB; through
    /// `WebAssembly.instantiate`, 4920 -> 4016). Bootstrap's own programs decode back to back,
    /// where a release after each only refaulted the same loader code (an empty script's run
    /// 11 -> 18 ms). Decodes after bootstrap release at most once per interval, as code
    /// generation does (`resident_pages::at_compile_phase`): an npm package decodes hundreds
    /// of modules back to back, and a release after each paged out every mapping again
    /// (lodash scenario, x86_64 VM, 2026-10-22: 45,700 madvise calls, 87 -> 372 ms).
    fn cached_program_decoded(&mut self) {
        if self.bootstrapped {
            crate::host::resident_pages::at_compile_phase(
                quench_runtime::CompilePhase::CodeGeneration,
            );
        }
    }

    fn proper_tail_calls(&self) -> bool {
        false
    }

    fn allows_natives_syntax(&self) -> bool {
        self.shared_state.borrow().exec_argv.iter().any(|flag| {
            matches!(
                flag.as_str(),
                "--allow-natives-syntax" | "--allow_natives_syntax"
            )
        })
    }

    fn nonextensible_applies_to_private(&self) -> bool {
        false
    }

    /// Node agents (the main thread and workers) may block in `Atomics.wait`.
    fn can_block(&self) -> bool {
        true
    }

    fn write_line(&mut self, text: &str) {
        let output = self.shared_state().borrow().output.clone();
        match output {
            Some(output) => output(&format!("{text}\n")),
            None => quench_runtime::Host::write_line(&mut SystemHost, text),
        }
    }

    fn clock_millis(&mut self) -> f64 {
        quench_runtime::Host::clock_millis(&mut SystemHost)
    }

    fn validate_wasm(&mut self, bytes: &[u8], mode: quench_runtime::ExecutionMode) -> bool {
        WASM_ROUTES
            .get()
            .is_some_and(|routes| (routes.validate)(bytes, mode))
    }

    fn compile_wasm(
        &mut self,
        bytes: &[u8],
        mode: quench_runtime::ExecutionMode,
    ) -> Result<quench_runtime::WasmModule, String> {
        let routes = WASM_ROUTES
            .get()
            .ok_or("WebAssembly compilation is not available in this host")?;
        (routes.compile)(bytes, mode)
    }

    fn resolve_dynamic_import(
        &mut self,
        referrer: &str,
        specifier: &str,
    ) -> Result<Option<quench_runtime::ModuleSource>, quench_runtime::ModuleLoadError> {
        self.resolve_module_request(referrer, specifier, false)
    }

    fn validate_module_type(
        &mut self,
        module: &quench_runtime::ModuleSource,
        module_type: &str,
    ) -> Result<(), quench_runtime::ModuleLoadError> {
        let url = self.import_meta_url(&module.name);
        esm_errors::validate_type(&url, module_type)
    }

    fn import_meta_url(&mut self, source_name: &str) -> String {
        if source_name.starts_with("node:")
            || source_name.starts_with(FILE_SCHEME)
            || source_name.starts_with("<")
        {
            return source_name.to_owned();
        }
        let path = std::path::Path::new(source_name);
        let absolute = if path.is_absolute() {
            path.to_path_buf()
        } else {
            std::env::current_dir()
                .map(|cwd| cwd.join(path))
                .unwrap_or_else(|_| path.to_path_buf())
        };
        url::Url::from_file_path(absolute)
            .map(|url| url.to_string())
            .unwrap_or_else(|_| source_name.to_owned())
    }

    fn import_meta_filename(&mut self, source_name: &str) -> Option<String> {
        let path = if source_name.starts_with(FILE_SCHEME) {
            url::Url::parse(source_name).ok()?.to_file_path().ok()?
        } else if source_name.starts_with("node:") || source_name.starts_with('<') {
            return None;
        } else {
            std::path::PathBuf::from(source_name)
        };
        let absolute = if path.is_absolute() {
            path
        } else {
            std::env::current_dir().ok()?.join(path)
        };
        let canonical = std::fs::canonicalize(&absolute).unwrap_or(absolute);
        Some(canonical.to_string_lossy().into_owned())
    }

    fn initializes_import_meta(&self) -> bool {
        self.shared_state.borrow().hmr.is_some()
    }

    fn initialize_import_meta(
        context: &mut NativeContext<'_>,
        source_name: &str,
        import_meta: quench_runtime::RootId,
    ) -> Result<(), RootedError> {
        crate::host::hmr::initialize_import_meta(context, source_name, import_meta)
    }

    fn stack_source_name(&mut self, source_name: &str, is_module: bool) -> String {
        if is_module {
            self.import_meta_url(source_name)
        } else if self.eval_builtin_globals && source_name == self.inline_source.compilation_name()
        {
            self.inline_source.label().to_owned()
        } else {
            source_name.to_owned()
        }
    }

    fn create_promise_context(
        &mut self,
        parent: Option<quench_runtime::HostExecutionContext>,
    ) -> Option<quench_runtime::HostExecutionContext> {
        crate::modules::async_hooks_shared_vm::create_promise_context(&self.shared_state, parent)
    }

    fn initialize_promise(
        context: &mut NativeContext<'_>,
        promise: quench_runtime::RootId,
        resource: quench_runtime::HostExecutionContext,
    ) -> Result<(), RootedError> {
        crate::modules::async_hooks_shared_vm::initialize_promise(context, promise, resource)
    }

    fn promise_job_boundary(
        context: &mut NativeContext<'_>,
        resource: quench_runtime::HostExecutionContext,
        before: bool,
    ) -> Result<(), RootedError> {
        crate::modules::async_hooks_shared_vm::promise_job_boundary(context, resource, before)
    }

    fn promise_settled(
        context: &mut NativeContext<'_>,
        resource: quench_runtime::HostExecutionContext,
    ) -> Result<(), RootedError> {
        crate::modules::async_hooks_shared_vm::promise_settled(context, resource)
    }

    fn capture_job_context(
        &mut self,
        resource: Option<quench_runtime::HostExecutionContext>,
    ) -> Option<quench_runtime::HostExecutionContext> {
        crate::modules::async_hooks_shared_vm::capture_job_context(&self.shared_state, resource)
            .map(quench_runtime::HostExecutionContext)
    }

    fn enter_job_context(
        &mut self,
        context: quench_runtime::HostExecutionContext,
    ) -> Option<quench_runtime::HostExecutionContext> {
        let previous =
            crate::modules::async_hooks_shared_vm::enter_job_context(&self.shared_state, context.0);
        Some(quench_runtime::HostExecutionContext(previous))
    }

    fn restore_job_context(&mut self, previous: Option<quench_runtime::HostExecutionContext>) {
        if let Some(previous) = previous {
            crate::modules::async_hooks_shared_vm::restore_job_context(
                &self.shared_state,
                previous.0,
            );
        }
    }

    fn enter_unobserved_job(
        &mut self,
        entered: bool,
    ) -> Option<quench_runtime::HostExecutionContext> {
        crate::modules::async_hooks_shared_vm::enter_unobserved_job(&self.shared_state, entered)
            .map(quench_runtime::HostExecutionContext)
    }

    #[inline]
    fn end_unobserved_job(&mut self) -> Vec<quench_runtime::RootId> {
        crate::modules::async_hooks_shared_vm::end_unobserved_job(&self.shared_state)
    }

    fn leave_unobserved_job(&mut self) -> Vec<quench_runtime::RootId> {
        crate::modules::async_hooks_shared_vm::leave_unobserved_job(&self.shared_state)
    }

    fn release_job_context(
        &mut self,
        context: quench_runtime::HostExecutionContext,
    ) -> Vec<quench_runtime::RootId> {
        crate::modules::async_hooks_shared_vm::release_job_context(&self.shared_state, context.0)
    }

    fn release_promise_contexts(&mut self, contexts: &[quench_runtime::HostExecutionContext]) {
        crate::modules::async_hooks_shared_vm::release_promise_contexts(
            &self.shared_state,
            contexts,
        );
    }

    fn function_count(&self) -> usize {
        OPERATION_DESCRIPTORS.len()
    }

    fn global_functions(&self) -> Vec<quench_runtime::HostFunctionId> {
        global_operations()
    }

    fn function_descriptor(&self, index: usize) -> Option<HostFunctionDescriptor> {
        OPERATION_DESCRIPTORS.get(index).copied()
    }

    fn function_callback(&self, index: usize) -> Option<HostCallback> {
        // A build-time evaluation runs only the operations its gate admits (`aot::prefix`).
        if crate::aot::prefix::armed() {
            let name = OPERATION_DESCRIPTORS.get(index)?.name;
            if !crate::aot::prefix::admits(name) {
                crate::aot::prefix::refuse(crate::aot::prefix::input_of(name));
                return Some(crate::aot::prefix::refused);
            }
        }
        (index < self.capabilities.operations.len()).then(|| self.capabilities.callback(index))
    }

    /// A build-time run saved at rest settles only the lazy globals whose initializers its
    /// gate admits (`aot::prefix`): any other initializer is an input the image reads as it runs.
    fn settles_at_rest(&self, index: usize) -> bool {
        !crate::aot::prefix::armed()
            || OPERATION_DESCRIPTORS
                .get(index)
                .is_some_and(|descriptor| crate::aot::prefix::admits(descriptor.name))
    }

    fn function_row(&self, index: usize) -> Option<quench_runtime::staged::host_rows::HostRow> {
        OPERATION_ROWS.get(index).copied().flatten()
    }

    /// The host operations a lane calls beside its frameless activations: each reads no
    /// frame, only argument values and host state, and enters guest code, if at all, through
    /// the runtime's calls (`Host::host_function_runs_beside_activations`).
    fn host_function_runs_beside_activations(&self, index: usize) -> bool {
        BESIDE_OPERATIONS
            .get(index / u64::BITS as usize)
            .is_some_and(|word| word & (1 << (index % u64::BITS as usize)) != 0)
    }

    fn initialize(context: &mut NativeContext<'_>) -> Result<(), RootedError> {
        crate::host::resident_pages::release_read_only_pages();
        // Each step stores what it builds in the heap or retains it, so its own handles are
        // released as it ends (`scoped`) instead of piling up for the whole bootstrap.
        context.scoped(crate::modules::text_decoder_shared_vm::install_global)?;
        #[cfg(feature = "profile-memory")]
        context.profile_memory_checkpoint("node_text_decoder");
        node_state(context).borrow_mut().reset_cached_vm_roots();
        context.scoped(crate::modules::process_shared_vm::initialize)?;
        #[cfg(feature = "profile-memory")]
        context.profile_memory_checkpoint("node_process");
        crate::host::resident_pages::release_read_only_pages();
        context.scoped(|context| {
            crate::modules::events_shared_vm::initialize_targets(context)?;
            crate::modules::async_hook_registry_shared_vm::initialize(context).map(|_| ())
        })?;
        #[cfg(feature = "profile-memory")]
        context.profile_memory_checkpoint("node_event_target_polyfill");
        context.scoped(install_event_emitter)?;
        #[cfg(feature = "profile-memory")]
        context.profile_memory_checkpoint("node_event_emitter_polyfill");
        crate::host::resident_pages::release_read_only_pages();
        context.scoped(install_gc_global)?;
        context.scoped(crate::modules::timers_shared_vm::install_promisify_globals)?;
        commonjs::initialize(context)?;
        #[cfg(feature = "profile-memory")]
        context.profile_memory_checkpoint("node_commonjs");
        node_host(context).bootstrapped = true;
        Ok(())
    }

    fn resume(context: &mut NativeContext<'_>) -> Result<(), RootedError> {
        Self::resume_at_rest(context)?;
        if !node_host(context).bootstrapped {
            commonjs::finish_initialize(context)?;
            node_host(context).bootstrapped = true;
        }
        Ok(())
    }

    /// A run saved at its wait for input (`aot::prefix::reach_wait`) finished installing
    /// before it was saved: only the process's own inputs are bound again.
    fn resume_at_rest(context: &mut NativeContext<'_>) -> Result<(), RootedError> {
        crate::host::resident_pages::release_read_only_pages();
        context.scoped(crate::modules::process_shared_vm::refresh_identity)?;
        context.scoped(commonjs::refresh_module_paths)?;
        #[cfg(feature = "profile-memory")]
        context.profile_memory_checkpoint("node_resume_identity");
        context.scoped(crate::modules::performance_binding_shared_vm::refresh_time_origins)?;
        #[cfg(feature = "profile-memory")]
        context.profile_memory_checkpoint("node_resume_time_origins");
        Ok(())
    }
}
