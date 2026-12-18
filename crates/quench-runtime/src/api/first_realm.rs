//! One-shot entries own construction and installation before lending a runtime to the host.
use super::*;
use crate::{EntryRuntime, ExecutionMode, MemoryPolicy, Teardown};

/// A single-use borrow issued only while constructing an entry, before the VM has escaped.
pub(crate) struct FirstRealm<'a>(&'a mut Vm);

impl<'a> FirstRealm<'a> {
    pub(crate) fn vm(&self) -> &Vm {
        self.0
    }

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
        let program = program.into();
        Self::with_prepared(
            host,
            program,
            |host| Runtime::new_bare(host),
            mode,
            memory,
            teardown,
            |runtime, program| {
                FirstRealm(&mut runtime.vm).run_entry(program, RealmScope::Bare, false)
            },
        )
    }

    /// Execute a bare entry with a host-proven scalar bootstrap in place of the usual host
    /// statics initializer, while retaining the bare host globals and record bindings.
    pub fn run_projected_bare(
        host: H,
        program: impl Into<Rc<ResidualProgram>>,
        mode: ExecutionMode,
        memory: MemoryPolicy,
        teardown: Teardown,
        alias: &'static str,
        initialize: for<'a> fn(&mut crate::NativeContext<'a>) -> Result<(), crate::RootedError>,
    ) -> Result<(), JsError> {
        let program = program.into();
        Self::with_prepared(
            host,
            program,
            |host| Runtime::new_bare(host),
            mode,
            memory,
            teardown,
            |runtime, program| {
                FirstRealm(&mut runtime.vm).run_bare_projected(&program, alias, initialize)
            },
        )
    }

    /// Instantiate a module without imports in its own core realm. The instance and its
    /// roots belong to this entry. Use a persistent runtime to supply existing imports.
    pub fn with_wasm_module<R>(
        host: H,
        module: &crate::WasmModule,
        mode: ExecutionMode,
        memory: MemoryPolicy,
        teardown: Teardown,
        run: impl FnOnce(&mut Runtime<H>, &crate::WasmInstance) -> Result<R, JsError>,
    ) -> Result<R, JsError> {
        Self::with_prepared(
            host,
            module,
            |host| Runtime::new_bare(host),
            mode,
            memory,
            teardown,
            |runtime, module| {
                let instance = FirstRealm(&mut runtime.vm).instantiate(module)?;
                crate::host::phase_end(crate::host::PhaseEnd::EntryCompiled);
                run(runtime, &instance)
            },
        )
    }

    /// Prepare the first program with access to the host alone. Only after the
    /// first execution attempt may the embedder use the VM to settle jobs or errors.
    pub fn with_deferred_entry<R, E>(
        host: H,
        mode: ExecutionMode,
        memory: MemoryPolicy,
        teardown: Teardown,
        prepare: impl FnOnce(&mut H) -> Result<ResidualProgram, E>,
        finish: impl FnOnce(&mut Runtime<H>, &ResidualProgram, Result<(), JsError>) -> Result<R, E>,
    ) -> Result<R, E> {
        Self::with_projected_entry(host, mode, memory, teardown, prepare, finish, |_| None)
    }

    /// Prepare an entry with the host alone, then run it with a realm projected for that
    /// program when the host supplies an initializer and the scalar proof accepts it.
    /// The projected initializer must install every host facility the entry will use.
    /// Neither it nor this entry may require another realm initialization step after
    /// the scalar realm is installed.
    pub fn with_projected_entry<R, E>(
        mut host: H,
        mode: ExecutionMode,
        memory: MemoryPolicy,
        teardown: Teardown,
        prepare: impl FnOnce(&mut H) -> Result<ResidualProgram, E>,
        finish: impl FnOnce(&mut Runtime<H>, &ResidualProgram, Result<(), JsError>) -> Result<R, E>,
        project: fn(
            &H,
        ) -> Option<
            for<'a> fn(&mut crate::NativeContext<'a>) -> Result<(), crate::RootedError>,
        >,
    ) -> Result<R, E> {
        let program = Rc::new(prepare(&mut host)?);
        // Resolve the host's opt-in while only the host is borrowed. The callback is consumed
        // only after validation and the entry check in `run_deferred_projected`.
        let candidate = project(&host);
        Self::with_prepared(
            host,
            program,
            |host| Runtime::new(host),
            mode,
            memory,
            teardown,
            |runtime, program| {
                let execution =
                    FirstRealm(&mut runtime.vm).run_deferred_projected(&program, candidate);
                finish(runtime, &program, execution)
            },
        )
    }

    /// Execute a script in a new complete realm and drain its jobs.
    pub fn run_script(
        host: H,
        program: impl Into<Rc<ResidualProgram>>,
        mode: ExecutionMode,
        memory: MemoryPolicy,
        teardown: Teardown,
    ) -> Result<(), JsError> {
        let program = program.into();
        Self::with_prepared(
            host,
            program,
            |host| Runtime::new(host),
            mode,
            memory,
            teardown,
            |runtime, program| {
                FirstRealm(&mut runtime.vm).run_entry(program, RealmScope::Complete, true)
            },
        )
    }
}

impl<'a> FirstRealm<'a> {
    fn run_bare_projected(
        self,
        program: &Rc<ResidualProgram>,
        alias: &'static str,
        initialize: for<'b> fn(&mut crate::NativeContext<'b>) -> Result<(), crate::RootedError>,
    ) -> Result<(), JsError> {
        let vm = self
            .checked(program)?
            .install_bare_with_projection(program, alias, initialize)?;
        crate::host::phase_end(crate::host::PhaseEnd::EntryCompiled);
        vm.run_main(program, false).map(drop)
    }

    fn run_deferred_projected(
        self,
        program: &Rc<ResidualProgram>,
        candidate: Option<crate::entry_runtime::ScalarEntryInitializer>,
    ) -> Result<(), JsError> {
        let vm = self
            .checked(program)?
            .install_with_projection(program, RealmScope::Complete, candidate)?;
        if program.is_module() {
            crate::host::phase_end(crate::host::PhaseEnd::EntryCompiled);
        }
        vm.run_main(program, false).map(drop)
    }

    /// Runs an entry whose compilation and boot are over when its realm is installed.
    fn run_entry(self, program: Rc<ResidualProgram>, scope: RealmScope, drain: bool) -> Result<(), JsError> {
        let vm = self.installed(&program, scope)?;
        crate::host::phase_end(crate::host::PhaseEnd::EntryCompiled);
        vm.run_main(&program, drain).map(drop)
    }

    /// The VM with `program` checked and its realm installed.
    fn installed(self, program: &Rc<ResidualProgram>, scope: RealmScope) -> Result<&'a mut Vm, JsError> {
        self.checked(program)?.install(program, scope)
    }

    fn checked(self, program: &ResidualProgram) -> Result<Self, JsError> {
        program.validate_unless_proven().map_err(JsError::validation)?;
        self.0.check_entry(program)?;
        Ok(self)
    }
}
