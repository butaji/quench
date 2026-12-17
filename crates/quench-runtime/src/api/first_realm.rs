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
        Self::with(|| Runtime::new_bare(host), mode, memory, teardown, |runtime| {
            FirstRealm(&mut runtime.vm).run_entry(program.into(), RealmScope::Bare, false)
        })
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
        Self::with(|| Runtime::new_bare(host), mode, memory, teardown, |runtime| {
            let instance = FirstRealm(&mut runtime.vm).instantiate(module)?;
            crate::host::phase_end(crate::host::PhaseEnd::EntryCompiled);
            run(runtime, &instance)
        })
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
        Self::with(|| Runtime::new(host), mode, memory, teardown, |runtime| {
            let program = Rc::new(prepare(runtime.host_mut())?);
            let execution = FirstRealm(&mut runtime.vm).run_deferred(&program);
            finish(runtime, &program, execution)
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
            FirstRealm(&mut runtime.vm).run_entry(program.into(), RealmScope::Complete, true)
        })
    }
}

impl<'a> FirstRealm<'a> {
    /// A module is the prepared entry itself. Its compilation precedes realm installation,
    /// so both are complete here. A script can be a host bootstrap that compiles its own
    /// entry and signals the boundary during installation.
    fn run_deferred(self, program: &Rc<ResidualProgram>) -> Result<(), JsError> {
        let vm = self.installed(program, RealmScope::Complete)?;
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
        program.validate_unless_proven().map_err(JsError::validation)?;
        self.0.check_entry(program)?;
        self.install(program, scope)
    }
}
