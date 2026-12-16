use crate::vm::Vm;
use crate::{EntryRuntime, ExecutionMode, MemoryPolicy, Teardown};
use crate::vm::builtins::RealmScope;
use crate::vm::engine_calls::EngineVm;
use crate::{Diagnostic, Engine, Host, JsError, ResidualProgram, RootId, Value};
use std::rc::Rc;

#[path = "api_embedding.rs"]
mod embedding;
pub use embedding::RootedError;
#[path = "api_native.rs"]
mod native;
#[path = "api_roots.rs"]
mod roots;
#[path = "api_snapshots.rs"]
mod snapshots;
#[path = "api_wasm.rs"]
mod wasm;
pub(crate) use native::CompiledScriptState;
pub use native::{
    ArrayPrimordial, BoxedBrand, BufferStorage, BuiltinBrand, BuiltinData, CollectionContext,
    CollectionPreview, CompiledScript, CoroutineResume, CoroutineStatus, DescriptorFields,
    DeserializerDelegate, Detach, ErrorSourcePosition, HostCallback, HostClosure, HostFunction,
    HostFunctionDescriptor, HostFunctionId, HostBinding, HostWeakRoot, IntactBuiltin, META_HOOK_COUNT, MetaHook,
    ModuleAcceptArguments, ModuleAcceptCallback, NativeArithmetic, NativeContext, PreparedScript,
    PromiseSnapshot, RootScopeMark, RootedIterator, SerializerDelegate, SourceStackFrame,
    SynchronousModule, ValueType,
};

/// The syntax context used when compiling source. Script and Module use
/// their OXC parse goals; contextual Eval requires an active guest activation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceKind {
    Script,
    Module,
    Eval,
}

/// A named source unit submitted to the specializer.
#[derive(Clone, Copy, Debug)]
pub struct ExecutionRequest<'a> {
    pub source: &'a str,
    pub name: &'a str,
    pub kind: SourceKind,
}

/// A host-visible Promise rejection notification produced at an execution
/// checkpoint. Runtime event methods return owned roots: release each after
/// dispatch. NativeContext event methods instead scope these roots to the
/// callback frame; retain explicitly to carry one beyond that frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PromiseRejectionEvent {
    Unhandled {
        id: u64,
        promise: RootId,
        reason: RootId,
    },
    Handled {
        id: u64,
        promise: RootId,
    },
}

impl<'a> ExecutionRequest<'a> {
    pub fn script(source: &'a str, name: &'a str) -> Self {
        Self {
            source,
            name,
            kind: SourceKind::Script,
        }
    }
}

impl Engine {
    /// Compile a source unit through the single OXC-to-residual boundary.
    pub fn compile(request: ExecutionRequest<'_>) -> Result<ResidualProgram, Vec<Diagnostic>> {
        match request.kind {
            SourceKind::Script => Self::specialize(request.source, request.name),
            SourceKind::Module => Self::specialize_module(request.source, request.name),
            SourceKind::Eval => Err(vec![Diagnostic::unsupported(
                request.name,
                "eval compilation requires an activation context",
            )]),
        }
    }
}

/// Explicit compile/execute owner.  Keeping the host and VM together prevents
/// callers from bypassing residual validation or creating an uninitialized VM.
///
/// The VM names no host type (`Vm::host` is erased), so the runtime is compiled once; this
/// wrapper only keeps the host's type for the embedder's `host_mut` and snapshot hooks.
/// The process status of an entry whose top-level await never settled.
pub const UNSETTLED_TOP_LEVEL_AWAIT_EXIT: u8 = 13;

#[quench_macros::test_visible]
pub struct Runtime<H: Host> {
    vm: Vm,
    host: std::marker::PhantomData<fn() -> H>,
}

impl<H: Host> Runtime<H> {
    pub fn new(host: H) -> Self {
        Self {
            vm: Vm::new(host),
            host: std::marker::PhantomData,
        }
    }
    /// A runtime that runs only code its image archived: it installs no JIT or source routes.
    pub fn new_static(host: H) -> Self {
        Self {
            vm: Vm::new_static(host),
            host: std::marker::PhantomData,
        }
    }
    /// A static runtime that installs only the intrinsic families `builtins` names: an image
    /// whose program reaches none of a family's intrinsics keeps its realm objects, install
    /// time and (through the table's `None` entries) its installer code out.
    pub fn new_static_with_builtins(host: H, builtins: &'static crate::BuiltinTable) -> Self {
        Self {
            vm: Vm::new_static_with_builtins(host, builtins),
            host: std::marker::PhantomData,
        }
    }

    /// A runtime whose host owns all language builtins and globals (`BuiltinTable::NONE`): a
    /// language front-end's. Its engine is `new`'s, every tier and lane row installed by the
    /// runtime, so a front-end chooses none of them.
    pub fn new_bare(host: H) -> Self {
        Self {
            vm: Vm::new_with_builtins(host, Default::default(), &crate::BuiltinTable::NONE),
            host: std::marker::PhantomData,
        }
    }
    /// A runtime only ever restored from one saved at rest (`restore_native_at_rest` of a
    /// `snapshot_at_rest`): it never installs its host.
    pub fn new_at_rest(host: H) -> Self {
        Self {
            vm: Vm::new_at_rest(host),
            host: std::marker::PhantomData,
        }
    }
    /// A runtime only ever restored from its startup snapshot (`execute_native_from_snapshot`):
    /// it never installs its host, compiles source or runs the JIT, so a binary that makes
    /// only such runtimes links none of them.
    pub fn new_restored(host: H) -> Self {
        Self {
            vm: Vm::new_restored(host),
            host: std::marker::PhantomData,
        }
    }
    /// What this runtime's tiers did, counted whatever diagnostics are on.
    pub fn tier_events(&self) -> &crate::TierEvents {
        self.vm.tier_events()
    }

    /// Takes `images` (compiled ahead from this runtime's program) as its functions' first bodies.
    /// An image that does not link is kept unlinked, and its link error is returned.
    pub fn load_ahead_images(&mut self, images: crate::AheadImages) -> Result<(), String> {
        self.vm.load_ahead_images(images)
    }
    /// Choose how JavaScript and Wasm functions execute; see [`ExecutionMode`].
    pub fn set_execution_mode(&mut self, mode: crate::ExecutionMode) {
        self.vm.set_execution_mode(mode);
        if mode.compiles() {
            self.vm.enable_lane_methods();
        }
    }

    /// Compile each Wasm module whole at its first call under [`crate::ExecutionMode::Compiled`],
    /// instead of starting it in the interpreter and compiling it once it runs long: a
    /// conformance run uses it to exercise every module's compiled code.
    pub fn compile_wasm_eagerly(&mut self) {
        self.vm.compile_wasm_eagerly();
    }

    /// Choose how this runtime trades memory for speed; see [`crate::MemoryPolicy`]. Set it
    /// at startup, before the program runs; a runtime that sets none uses the default.
    pub fn set_memory_policy(&mut self, policy: crate::MemoryPolicy) {
        self.vm.set_memory_policy(policy);
    }

    pub fn memory_policy(&self) -> crate::MemoryPolicy {
        self.vm.memory_policy()
    }

    /// Construct the Vm on this thread with an owned cancellation authority.
    pub fn new_with_execution_interrupt(host: H, interrupt: crate::ExecutionInterrupt) -> Self {
        Self {
            vm: Vm::new_with_execution_interrupt(host, interrupt),
            host: std::marker::PhantomData,
        }
    }

    pub fn execution_interrupt_handle(&self) -> crate::ExecutionInterrupt {
        self.vm.execution_interrupt_handle()
    }

    /// Native-only requests rejected during this runtime's lifetime, including
    /// guest-caught source-compilation errors. A conformance host must not
    /// mistake those capability rejections for expected JavaScript errors.
    pub fn native_execution_rejections(&self) -> u64 {
        self.vm.native_execution_rejections()
    }

    pub fn execution_mode(&self) -> crate::ExecutionMode {
        self.vm.execution_mode()
    }

    /// Ends this runtime for a process that exits next. The host is dropped, so its effects
    /// (flushed output, terminated workers, closed handles) happen as on any drop; the heap
    /// and compiled programs, which hold only this process's memory, are left to the
    /// operating system instead of being freed one allocation at a time. Ended in place, so
    /// the runtime is not copied out first.
    ///
    /// # Safety
    /// `runtime` is never used, taken or dropped again.
    pub unsafe fn end_for_process_exit(runtime: &mut std::mem::ManuallyDrop<Self>) {
        // SAFETY: the caller never uses the runtime again.
        unsafe { runtime.vm.end_for_process_exit() };
    }

    pub fn host_mut(&mut self) -> &mut H {
        crate::host::host_as::<H>(&mut *self.vm.host)
    }

    pub fn into_host(self) -> H {
        let mut vm = self.vm;
        let host = std::mem::replace(&mut vm.host, Box::new(crate::host::SystemHost));
        let any: Box<dyn std::any::Any> = host;
        match any.downcast::<H>() {
            Ok(host) => *host,
            Err(_) => unreachable!("a runtime's VM holds the host it was built with"),
        }
    }

    fn execute_value(&mut self, program: &ResidualProgram) -> Result<Value, JsError> {
        program
            .validate_unless_proven()
            .map_err(JsError::validation)?;
        self.vm.execute(program)
    }

    /// Execute without exposing a guest handle to the host.
    pub fn execute(&mut self, program: &ResidualProgram) -> Result<(), JsError> {
        self.execute_value(program).map(drop)
    }

    /// Execute `program` in a bare realm without installing guest-language builtins or prototypes.
    /// Move a one-shot program in, or borrow it to retain an independent copy.
    pub fn execute_bare(
        &mut self,
        program: impl Into<Rc<ResidualProgram>>,
    ) -> Result<(), JsError> {
        self.execute_entry(program.into(), RealmScope::Bare)
    }

    fn execute_entry(
        &mut self,
        program: Rc<ResidualProgram>,
        scope: RealmScope,
    ) -> Result<(), JsError> {
        program
            .validate_unless_proven()
            .map_err(JsError::validation)?;
        self.vm.execute_in_realm(&program, scope, &[], false).map(drop)
    }

    /// Stage thread-local native artifacts without moving code ownership into
    /// the host. Missing keys defer to Host::kept_native_program; errors do not.
    #[cfg(feature = "native-execution")]
    pub fn set_native_program_resolver(
        &mut self,
        resolver: impl Fn(
            &str,
            &[&str],
        ) -> Result<Option<crate::NativeJsProgram>, crate::NativeSourceError>
        + 'static,
    ) {
        self.vm.set_native_program_resolver(resolver);
    }

    /// Adopt an already type-erased resolver without allocating another wrapper.
    #[cfg(feature = "native-execution")]
    pub fn set_native_program_resolver_boxed(
        &mut self,
        resolver: Box<crate::NativeProgramResolver>,
    ) {
        self.vm.set_native_program_resolver_boxed(resolver);
    }

    /// Execute an entry whose known functions are already native, retaining its
    /// code owner for closures and jobs that outlive this call.
    #[cfg(feature = "native-execution")]
    pub fn execute_native(&mut self, program: &crate::NativeJsProgram) -> Result<(), JsError> {
        self.vm.execute_native_program(program, true).map(drop)
    }

    /// Run a native entry while leaving jobs queued for the host event loop's
    /// checkpoints, just as `execute_deferred_jobs` does for a residual entry.
    #[cfg(feature = "native-execution")]
    pub fn execute_native_deferred_jobs(
        &mut self,
        program: &crate::NativeJsProgram,
    ) -> Result<(), JsError> {
        self.vm.execute_native_program(program, false).map(drop)
    }

    /// Resume canonical bootstrap state for this native program's exact atom namespace,
    /// then run through the shared installed-entry and host-resume path, leaving jobs queued.
    #[cfg(feature = "native-execution")]
    pub fn execute_native_from_snapshot(
        &mut self,
        snapshot: crate::KeptBytes,
        program: &crate::NativeJsProgram,
        read_host: impl FnOnce(&mut H, &mut crate::snapshot::Reader<'_>) -> crate::snapshot::SnapshotResult<()>,
    ) -> Result<(), JsError> {
        self.vm
            .restore_native_snapshot(snapshot, program, |host, reader| {
                read_host(crate::host::host_as::<H>(host), reader)
            })?;
        self.vm.execute_restored(program.residual()).map(drop)
    }

    /// Run precompiled global Scripts before a native entry in the same realm.
    #[cfg(feature = "native-execution")]
    pub fn execute_native_after_scripts(
        &mut self,
        scripts: &[crate::NativeJsProgram],
        program: &crate::NativeJsProgram,
    ) -> Result<(), JsError> {
        self.vm
            .execute_native_after_scripts(scripts, program)
            .map(drop)
    }

    /// Admit a precompiled dependency graph before global harness Scripts and
    /// the entry run. Native code stays owned by this runtime's module records.
    #[cfg(feature = "native-execution")]
    pub fn execute_native_module_graph(
        &mut self,
        scripts: &[crate::NativeJsProgram],
        modules: &[crate::NativeJsProgram],
        program: &crate::NativeJsProgram,
    ) -> Result<(), JsError> {
        self.vm
            .execute_native_module_graph(scripts, modules, program)
            .map(drop)
    }

    /// Evaluate each `(source, name)` as a global Script of the entry's realm,
    /// in order, then execute the entry. A module entry and the modules it
    /// loads observe the scripts' global bindings, as with host-run harnesses.
    pub fn execute_after_scripts(
        &mut self,
        scripts: &[(&str, &str)],
        program: &ResidualProgram,
    ) -> Result<(), JsError> {
        program
            .validate_unless_proven()
            .map_err(JsError::validation)?;
        self.vm.execute_after_scripts(scripts, program).map(drop)
    }

    /// Compiles an application's entry program, as `Engine::compile` does, and proves it valid.
    pub fn compile_entry(
        &mut self,
        request: ExecutionRequest<'_>,
    ) -> Result<ResidualProgram, Vec<Diagnostic>> {
        if !crate::DYNAMIC_EXECUTION_ENABLED {
            return Err(vec![Diagnostic::unsupported(
                request.name,
                "native guest code required: entry source compilation is unavailable",
            )]);
        }
        let eval = request.kind == SourceKind::Eval;
        let mut program = Engine::compile(request)?;
        if !eval && program.validate().is_ok() {
            program.validated.establish();
        }
        Ok(program)
    }

    /// Execute the entry while leaving VM jobs queued for the embedder's
    /// event-loop checkpoint. Call `run_host_jobs` after host nextTick work,
    /// then `finish_deferred_execution` once the host loop is complete.
    /// Pass an `Rc` to share the installed program with those later checkpoints.
    pub fn execute_deferred_jobs(
        &mut self,
        program: impl Into<Rc<ResidualProgram>>,
    ) -> Result<(), JsError> {
        self.execute_entry(program.into(), RealmScope::Complete)
    }

    /// Counts collections: a host weak root can die only when this changes.
    pub fn collection_epoch(&self) -> u64 {
        self.vm.collection_epoch()
    }

    /// Release WeakRef targets after the host completes a job and its microtasks.
    pub fn clear_kept_objects(&mut self) {
        self.vm.clear_kept_objects();
    }

    /// Drain VM jobs at a host-selected checkpoint, including module jobs.
    pub fn run_host_jobs(&mut self, program: &ResidualProgram) -> Result<(), JsError> {
        program
            .validate_unless_proven()
            .map_err(JsError::validation)?;
        self.vm.drain_host_jobs(program).map(drop)
    }

    /// Take already-reported Promises that became handled after the previous
    /// checkpoint. Dispatch these before snapshotting newly unhandled Promises.
    pub fn take_promise_rejection_handled_events(&mut self) -> Vec<PromiseRejectionEvent> {
        self.vm.take_promise_rejection_handled_events()
    }

    /// Snapshot still-unhandled Promise rejections after handled notifications
    /// have been dispatched. Returned roots remain valid until released.
    pub fn take_promise_rejection_unhandled_events(&mut self) -> Vec<PromiseRejectionEvent> {
        self.vm.take_promise_rejection_unhandled_events()
    }

    /// Mark one snapshotted rejection reported immediately before host dispatch.
    pub fn mark_promise_rejection_reported(&mut self, promise: RootId) -> Result<(), RootedError> {
        let promise = match self.vm.embedding_value(promise) {
            Ok(promise) => promise,
            Err(error) => return Err(self.retain_error(error)),
        };
        match self.vm.mark_promise_rejection_reported(promise) {
            Ok(()) => Ok(()),
            Err(error) => Err(self.retain_error(error)),
        }
    }

    /// Finish execution reporting after deferred host work.
    pub fn finish_deferred_execution(&mut self, program: &ResidualProgram) -> Result<(), JsError> {
        program
            .validate_unless_proven()
            .map_err(JsError::validation)?;
        self.vm.finish_deferred_execution();
        Ok(())
    }

    /// Query the main module's existing evaluation state after execution/jobs.
    /// The host decides what an unsettled evaluation means when its event loop ends.
    pub fn module_evaluation_pending(&self, program: &ResidualProgram) -> Result<bool, JsError> {
        self.vm.module_evaluation_pending(program)
    }

    /// Execute and retain the result under a generation-checked host root.
    pub fn execute_rooted(&mut self, program: &ResidualProgram) -> Result<RootId, JsError> {
        let value = self.execute_value(program)?;
        Ok(self.root(value))
    }
}

#[derive(Debug)]
pub enum RuntimeError {
    Diagnostics(Vec<Diagnostic>),
    Execution(JsError),
}

#[cfg(test)]
#[path = "api_promise_tests.rs"]
mod promise_tests;

/// The origin a host wrapper's `prefix` gives the source after it: the prefix's line
/// count and its last line's UTF-16 length, which compiler positions and diagnostic
/// excerpts discount. `None` past the compiler's position range.
pub fn wrapper_origin(prefix: &str) -> Option<(u32, u32)> {
    let lines = u32::try_from(prefix.bytes().filter(|byte| *byte == b'\n').count()).ok()?;
    let columns = u32::try_from(
        prefix
            .rsplit('\n')
            .next()
            .unwrap_or("")
            .encode_utf16()
            .count(),
    )
    .ok()?;
    Some((lines, columns))
}

/// A single-use borrow issued only while constructing an entry, before the VM has escaped.
pub(crate) struct FirstRealm<'a>(&'a mut Vm);

impl<'a> FirstRealm<'a> {
    pub(crate) fn into_vm(self) -> &'a mut Vm {
        self.0
    }
}

impl<H: Host> EntryRuntime<H> {
    /// Execute an owned chunk with host-provided globals and no job drain.
    pub fn run_bare(
        host: H,
        program: impl Into<Rc<ResidualProgram>>,
        mode: ExecutionMode,
        memory: MemoryPolicy,
        teardown: Teardown,
    ) -> Result<(), JsError> {
        Self::with(|| Runtime::new_bare(host), mode, memory, teardown, |runtime| {
            FirstRealm(&mut runtime.vm).run(program.into(), RealmScope::Bare, false)
        })
    }

    /// Execute a script in a new complete realm and drain its jobs.
    pub fn run_script(
        host: H,
        program: impl Into<Rc<ResidualProgram>>,
        mode: ExecutionMode,
        memory: MemoryPolicy,
        teardown: Teardown,
    ) -> Result<(), JsError> {
        Self::with(|| Runtime::new(host), mode, memory, teardown, |runtime| {
            FirstRealm(&mut runtime.vm).run(program.into(), RealmScope::Complete, true)
        })
    }
}

impl FirstRealm<'_> {
    fn run(self, program: Rc<ResidualProgram>, scope: RealmScope, drain: bool) -> Result<(), JsError> {
        program.validate_unless_proven().map_err(JsError::validation)?;
        self.0.check_entry(&program)?;
        let vm = self.install(&program, scope)?;
        vm.run_main(&program, drain).map(drop)
    }
}
