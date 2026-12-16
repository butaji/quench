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
            FirstRealm(&mut runtime.vm).run(program.into(), RealmScope::Bare, false)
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
        Self::with(|| Runtime::new(host), mode, memory, teardown, |runtime| {
            let instance = FirstRealm(&mut runtime.vm).instantiate(module)?;
            run(runtime, &instance)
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
