//! The `Host` trait: the embedder's side of a VM, the operations a host provides or observes.

use super::*;

mod intrinsic;
mod profile;

pub use intrinsic::HostIntrinsic;
pub use profile::HostProfile;

/// Observable properties of a host's plain, unnamed callbacks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallbackSurface {
    /// Install the standard own name and length properties.
    JavaScript,
    /// The guest can call the value but cannot inspect its properties.
    Opaque,
}

pub trait Host: core::any::Any {
    /// The host's constant execution facts (`HostProfile`), read once when its VM is made.
    fn profile(&self) -> HostProfile {
        HostProfile::standard()
    }

    /// Whether host function `index` (into `functions`) observes the frame stack only by
    /// calling guest code, capturing an error's stack or making a collection due, so a lane
    /// may call it while its frameless activations stay frameless: each of those first makes
    /// them frames (`Vm::materialize_deferred_lane`). A host function that reads frames any
    /// other way (source positions, callers) must answer `false`, as the default does.
    /// Read this proof from operation metadata in constant time; the VM keeps no separate
    /// per-instance copy of the host's declared policy.
    fn host_function_runs_beside_activations(&self, _index: usize) -> bool {
        false
    }

    /// Whether host function `index` is a leaf: it runs beside activations and, besides, calls no guest code
    /// (no metamethod, callback or hook), depends on no realm, and changes nothing before it can raise, so a call
    /// that raises can run again in full. A lane calls a leaf in place, over the call's window, without a native
    /// activation (`Vm::host_value_in_place`). Read it from operation metadata in constant time.
    fn host_function_runs_no_guest_code(&self, _index: usize) -> bool {
        false
    }

    /// Optional runtime intrinsic implemented directly by the VM for host function `index`.
    fn host_function_intrinsic(&self, _index: usize) -> Option<HostIntrinsic> {
        None
    }

    /// Whether Promise lifecycle observers are active now. While none are,
    /// Promise allocation and optimized await stay free of embedding callbacks
    /// and of per-Promise host resources.
    fn observes_promise_lifecycle(&self) -> bool {
        false
    }

    /// Whether `promise_job_boundary` may do anything now; while it is false the VM skips
    /// the call, and its context, around each Promise job.
    fn observes_promise_job_boundaries(&self) -> bool {
        true
    }

    /// A collection has finished or a full collection is starting. By default
    /// the process decides whether to release clean pages. A host can override
    /// this hook to apply the VM's memory policy or reclaim its own resources.
    fn at_collection_boundary(&mut self, policy: crate::MemoryPolicy) {
        if let Some(action) = DEFAULT_COLLECTION.get() {
            action(policy);
        }
    }

    /// A young collection is about to run (a full one's start is `at_collection_boundary`).
    fn before_collection(&mut self) {}

    /// Weak targets have been cleared and VM cleanup has finished. Release native resources
    /// owned by collected values before execution resumes, without running guest code.
    fn after_collection(_context: &mut crate::CollectionContext<'_>)
    where
        Self: Sized,
    {
    }

    /// Native code compiled ahead of time for a program's exact source-shaping key.
    /// Returning an image commits to its atom IDs and host ABI; an incompatible
    /// image fails admission rather than recompiling behind the host's back.
    #[cfg(feature = "native-execution")]
    fn kept_native_program(
        &mut self,
        _name: &str,
        _parts: &[&str],
    ) -> Result<Option<crate::NativeJsProgram>, NativeSourceError> {
        Ok(None)
    }

    /// A native compilation (a WebAssembly module's, or a JavaScript function's or loop
    /// region's) is about to start: like `at_collection_boundary`, the code about to run (the
    /// code generator) differs from the code that ran before it.
    fn before_native_compilation(&mut self) {
        if let Some(action) = DEFAULT_NATIVE_COMPILATION.get() {
            action(NativeCompilationBoundary::Before);
        }
    }

    /// A JavaScript native compilation has finished: the code generator's code and its
    /// scratch memory, freed by now, are no longer needed while the program runs on.
    fn after_native_compilation(&mut self) {
        if let Some(action) = DEFAULT_NATIVE_COMPILATION.get() {
            action(NativeCompilationBoundary::After);
        }
    }

    /// The runtime has read `bytes`, part of bytes a program decodes from (a snapshot's,
    /// `Runtime::restore_snapshot`, or a program's compact form), and
    /// reads them again only to decode a function's record on its first call: a host that
    /// mapped them may return their pages, so they are not resident beside what was decoded
    /// from them.
    fn kept_bytes_read(_bytes: &[u8])
    where
        Self: Sized,
    {
    }

    fn write_line(&mut self, text: &str);
    /// Write one host diagnostic line to the error stream. A host whose `console` writes to its
    /// own stream overrides this.
    fn write_err(&mut self, text: &str) {
        let _ = writeln!(io::stderr().lock(), "{text}");
    }
    fn clock_millis(&mut self) -> f64;

    /// V8's `--allow-natives-syntax`: eval code may carry its optimization directives
    /// (`%PrepareFunctionForOptimization(f)`), which then evaluate only their argument.
    fn allows_natives_syntax(&self) -> bool {
        false
    }

    /// Optional retained callback owning the host's Error stack policy,
    /// including dispatch of user prepareStackTrace hooks. Called as
    /// (global, error, callSites). The host owns the callback root's lifetime.
    fn error_stack_formatter(&self) -> Option<crate::RootId> {
        None
    }

    /// Stable native-operation table for this host's lifetime. Mutable host
    /// state belongs in `Self`; operation indices must never be reassigned.
    fn functions(&self) -> &[crate::HostFunction] {
        &[]
    }

    /// Whether plain callbacks expose JavaScript's own `name` and `length`
    /// properties. An opaque callable needs only its operation and environment.
    fn callback_surface() -> CallbackSurface
    where
        Self: Sized,
    {
        CallbackSurface::JavaScript
    }

    /// Metadata and callback projections share stable indices. Every index below
    /// this count must have a descriptor. Split catalogs may override these
    /// operations without constructing a combined address table.
    fn function_count(&self) -> usize {
        self.functions().len()
    }

    /// Declare distinct static global names once. A bare realm can reserve
    /// their slots before any callback refers to the global object.
    /// When supplied, this declaration supersedes `global_functions` in
    /// every scope and in abstract lookup.
    fn global_record(&self) -> Option<crate::HostGlobals> {
        None
    }

    /// The host functions the runtime installs as globals (`Vm::initialize_host`): those whose
    /// descriptor names a global.
    fn global_functions(&self) -> std::borrow::Cow<'static, [crate::HostBinding<'static>]> {
        if let Some(record) = self.global_record() {
            return std::borrow::Cow::Borrowed(record.bindings());
        }
        (0..self.function_count())
            .filter_map(|index| {
                let id = crate::HostFunctionId(u32::try_from(index).ok()?);
                crate::HostBinding::resolve(id, self.function_descriptor(index)?)
            })
            .collect::<Vec<_>>()
            .into()
    }

    fn function_descriptor(&self, index: usize) -> Option<crate::HostFunctionDescriptor> {
        self.functions().get(index).map(crate::HostFunction::descriptor)
    }

    fn function_callback(&self, index: usize) -> Option<crate::HostCallback> {
        self.functions().get(index).map(|binding| binding.call)
    }

    /// Whether a runtime about to be saved at rest may run host function `index` to settle
    /// a lazy global its program names (`Vm::prefetch_named_lazy_globals`).
    fn settles_at_rest(&self, _index: usize) -> bool {
        true
    }

    /// The staged row host function `index`'s calls run before its own steps
    /// (`staged::host_rows`), if it declares one.
    fn function_row(&self, _index: usize) -> Option<crate::staged::host_rows::HostRow> {
        None
    }

    /// Other global names installed by a bare host, beyond its global
    /// functions, bodies, strings, argument table and global alias.
    /// Return a complete list only for a realm with no implicit bindings
    /// or inherited globals. An open realm cannot prove a name absent.
    fn additional_globals(&self) -> Option<Vec<&'static str>> {
        None
    }

    /// Visit named methods installed on global tables. Undeclared members
    /// remain unknown, including any constants installed alongside them.
    fn global_methods(&self, _visit: &mut crate::staged::host_rows::MethodVisitor<'_>) {}

    /// Global closures whose bytecode is also available to the program.
    fn global_bodies(&self) -> &'static [crate::bytecode::GlobalBody] {
        &[]
    }

    /// Text bindings installed at realm creation. A program write or
    /// escape invalidates the initial value like any other global.
    fn global_strings(&self) -> &'static [(&'static str, &'static str)] {
        &[]
    }

    /// A global table containing the script name at zero and the process
    /// arguments at positive integer indices, when the host installs one.
    fn script_arguments(&self) -> Option<&'static str> {
        None
    }

    /// Install host-owned objects after shared intrinsics and native globals,
    /// before guest execution. Context roots expire when installation returns.
    fn initialize(_context: &mut crate::NativeContext<'_>) -> Result<(), crate::RootedError>
    where
        Self: Sized,
    {
        Ok(())
    }

    /// Continue installation in a VM restored from a startup snapshot this host's state was
    /// written into (`Runtime::write_snapshot`): what `initialize` does after the point the
    /// snapshot was taken at.
    fn resume(_context: &mut crate::NativeContext<'_>) -> Result<(), crate::RootedError>
    where
        Self: Sized,
    {
        Ok(())
    }

    /// `resume` for a runtime saved at rest, which finished installing before it was saved
    /// (`Runtime::new_at_rest`): only the process's own inputs are bound again.
    fn resume_at_rest(context: &mut crate::NativeContext<'_>) -> Result<(), crate::RootedError>
    where
        Self: Sized,
    {
        Self::resume(context)
    }

    /// Initialize host policy in a fresh ShadowRealm before guest execution.
    /// An optional callback owns this realm's Error formatting as
    /// (global, error, callSites). The VM traces it with the realm intrinsics;
    /// temporary context roots can be returned without retaining them.
    fn initialize_shadow_realm(
        _context: &mut crate::NativeContext<'_>,
        _global: crate::RootId,
    ) -> Result<Option<crate::RootId>, crate::RootedError>
    where
        Self: Sized,
    {
        Ok(None)
    }

    /// Allocate host metadata before Promise creation becomes observable. This
    /// phase cannot call guest code; reentrant init hooks see the stored identity.
    fn create_promise_context(
        &mut self,
        _parent: Option<HostExecutionContext>,
    ) -> Option<HostExecutionContext> {
        None
    }

    /// Observe creation of an actual Promise with its installed host identity.
    fn initialize_promise(
        _context: &mut crate::NativeContext<'_>,
        _promise: crate::RootId,
        _resource: HostExecutionContext,
    ) -> Result<(), crate::RootedError>
    where
        Self: Sized,
    {
        Ok(())
    }

    /// Observe execution boundaries and settlement of genuine Promise resources.
    fn promise_job_boundary(
        _context: &mut crate::NativeContext<'_>,
        _resource: HostExecutionContext,
        _before: bool,
    ) -> Result<(), crate::RootedError>
    where
        Self: Sized,
    {
        Ok(())
    }

    fn promise_settled(
        _context: &mut crate::NativeContext<'_>,
        _resource: HostExecutionContext,
    ) -> Result<(), crate::RootedError>
    where
        Self: Sized,
    {
        Ok(())
    }

    /// Capture the host context when the VM creates a Promise or thenable job.
    /// The returned token remains owned by that job until it runs or the VM
    /// collects it.
    fn capture_job_context(
        &mut self,
        _resource: Option<HostExecutionContext>,
    ) -> Option<HostExecutionContext> {
        None
    }

    /// Enter a captured host context around one queued Promise or thenable job
    /// and return the context to restore after the job completes.
    fn enter_job_context(
        &mut self,
        _context: HostExecutionContext,
    ) -> Option<HostExecutionContext> {
        None
    }

    /// Restore the host context returned by `enter_job_context`.
    fn restore_job_context(&mut self, _previous: Option<HostExecutionContext>) {}

    /// Enter the context of a job `capture_job_context` captured as `None`, unless the job
    /// queue has `entered` it for an earlier job. A host that observes the job now answers a
    /// fresh context, which the job enters, observes and releases as a captured one;
    /// otherwise the job runs, then `end_unobserved_job`. A host whose
    /// `observes_promise_lifecycle` is false should answer `None` once the queue has `entered`
    /// the context: the VM runs such a queue's consecutive unobserved await jobs in one
    /// resumption (`Vm::run_job_chain`), where a context answered runs the job as an observed
    /// one and ends the chain.
    fn enter_unobserved_job(&mut self, _entered: bool) -> Option<HostExecutionContext> {
        None
    }

    /// End an unobserved job in the context it shares with the queue's next ones: what the
    /// job left in it is released. Returned roots are released by the runtime.
    fn end_unobserved_job(&mut self) -> Vec<crate::RootId> {
        Vec::new()
    }

    /// Leave `enter_unobserved_job`'s context. Returned roots are released by the runtime.
    fn leave_unobserved_job(&mut self) -> Vec<crate::RootId> {
        Vec::new()
    }

    /// Release a completed or collected context snapshot. Returned roots are
    /// released by the runtime that owns them.
    fn release_job_context(&mut self, _context: HostExecutionContext) -> Vec<crate::RootId> {
        Vec::new()
    }

    /// Release the contexts `create_promise_context` gave promises that a collection freed.
    /// No promise, reaction or job names them again.
    fn release_promise_contexts(&mut self, _contexts: &[HostExecutionContext]) {}

    fn call_wasm(
        &mut self,
        _function: WasmHostFunctionId,
        _args: &[WasmHostValue],
    ) -> Result<Vec<WasmHostValue>, String> {
        Err("host does not provide Wasm functions".into())
    }

    /// Validate a binary without producing executable code. The default preserves
    /// existing compile-backed hosts; frontends can provide validation independently.
    fn validate_wasm(&mut self, bytes: &[u8], mode: crate::ExecutionMode) -> bool {
        self.compile_wasm(bytes, mode).is_ok()
    }

    /// Decode and validate a WebAssembly binary for the `WebAssembly` namespace, lowering
    /// it for `mode`. The error text becomes a `WebAssembly.CompileError` message. A host
    /// without a Wasm frontend cannot compile.
    fn compile_wasm(
        &mut self,
        _bytes: &[u8],
        _mode: crate::ExecutionMode,
    ) -> Result<crate::WasmModule, String> {
        Err("WebAssembly compilation is not available in this host".into())
    }

    /// Optional host-owned globals. The evaluator installs these only when
    /// the host explicitly advertises them; ordinary production hosts remain
    /// free of conformance or embedding-specific names.
    fn globals(&self) -> &'static [HostGlobal] {
        &[]
    }

    /// Resolve one dynamic-import request relative to its active source unit.
    /// `Ok(None)` means this host does not provide module loading.
    fn resolve_dynamic_import(
        &mut self,
        _referrer: &str,
        _specifier: &str,
    ) -> Result<Option<ModuleSource>, ModuleLoadError> {
        Ok(None)
    }

    /// Check a resolved module against the type its import requested (`with { type }`,
    /// `"javascript"` when absent): the host owns each module's format.
    fn validate_module_type(
        &mut self,
        _module: &ModuleSource,
        _module_type: &str,
    ) -> Result<(), ModuleLoadError> {
        Ok(())
    }

    /// Host-defined value for `import.meta.url`. Embeddings that use file paths
    /// for source names can expose the corresponding URL without changing the
    /// source identity used by module resolution.
    fn import_meta_url(&mut self, source_name: &str) -> String {
        source_name.to_owned()
    }

    /// Absolute filesystem name for a file-backed module. Non-file modules
    /// leave this unset, matching the optional Node `import.meta.filename`.
    fn import_meta_filename(&mut self, _source_name: &str) -> Option<String> {
        None
    }

    /// Whether `initialize_import_meta` adds fields to the `import.meta` objects it creates.
    fn initializes_import_meta(&self) -> bool {
        false
    }

    /// Add host-owned fields to `import_meta` after its standard fields are defined.
    fn initialize_import_meta(
        _context: &mut crate::NativeContext<'_>,
        _source_name: &str,
        _import_meta: crate::RootId,
    ) -> Result<(), crate::RootedError>
    where
        Self: Sized,
    {
        Ok(())
    }

    /// Display identity for source locations in captured stacks. This must not
    /// change the identity used to resolve imports or look up compiled programs.
    fn stack_source_name(&mut self, source_name: &str, _is_module: bool) -> String {
        source_name.to_owned()
    }

    /// Whether this host-resolved unit has a host-defined Module Source Object.
    /// JavaScript text and ordinary synthetic imports have no source representation.
    fn has_module_source(&self, _module: &ModuleSource) -> bool {
        false
    }

    fn done(&mut self, _text: Option<&str>) {}
}
