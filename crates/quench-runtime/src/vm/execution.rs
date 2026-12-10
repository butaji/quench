//! VM execution entry points: roots, script and module execution, snapshot restore and process exit.

use super::*;

impl Vm {
    /// Record a method-cache name, as a call site's first call does (tests).
    #[cfg(any(test, feature = "test-support"))]
    #[quench_macros::test_visible]
    pub(crate) fn name_method_atom(&mut self, atom: crate::bytecode::Atom) {
        self.method.cache_atoms.name(atom);
    }

    #[quench_macros::test_visible]
    pub(crate) fn execution_interrupt_handle(&self) -> crate::ExecutionInterrupt {
        self.execution.interrupt.clone()
    }

    #[inline]
    pub fn check_execution_interrupt(&self) -> Result<(), JsError> {
        if self.execution.interrupt.is_termination_requested() {
            Err(JsError::execution_terminated())
        } else {
            Ok(())
        }
    }

    #[quench_macros::test_visible]
    pub(crate) fn root(&mut self, value: Value) -> RootId {
        self.heap.root(value)
    }

    #[inline]
    pub(crate) fn update_root(&mut self, root: RootId, value: Value) -> bool {
        self.heap.update_root(root, value)
    }

    #[quench_macros::test_visible]
    pub(crate) fn root_value(&self, root: RootId) -> Option<Value> {
        self.heap.root_value(root)
    }

    #[quench_macros::test_visible]
    pub(crate) fn enqueue_job(&mut self, callback: Value, args: Vec<Value>) {
        self.realm.jobs.push_back(PendingJob::Call {
            callback,
            this: Value::UNDEFINED,
            args,
        });
    }

    #[quench_macros::test_visible]
    pub(crate) fn release_root(&mut self, root: RootId) -> bool {
        self.heap.release_root(root)
    }

    #[inline]
    pub(crate) fn root_scoped(&mut self, value: Value) -> RootId {
        self.heap.root_scoped(value)
    }

    #[inline]
    pub(crate) fn scoped_root_height(&self) -> usize {
        self.heap.scoped_root_height()
    }

    #[inline]
    pub(crate) fn release_root_scope(&mut self, height: usize) {
        self.heap.release_root_scope(height);
    }

    #[inline]
    pub(crate) fn release_root_scope_keeping(&mut self, height: usize, keep: &[RootId]) {
        self.heap.release_root_scope_keeping(height, keep);
    }

    /// Whether a global name read of `atom` may keep the global object's own data property as
    /// its hint: no realm, active or not, declares a global lexical binding of it, so a realm
    /// switch keeps every hint. A later declaration drops them (`note_global_lexical_names`).
    #[inline]
    pub fn global_name_hintable(&self, atom: Atom) -> bool {
        !self.realm.shadows_global_name(atom)
    }

    #[quench_macros::test_visible]
    pub(crate) fn execute(&mut self, program: &ResidualProgram) -> Result<Value, JsError> {
        self.execute_with_job_drain(program, &[], true)
    }

    /// Evaluate host-supplied global scripts, then `program`, in one realm.
    #[inline]
    pub(crate) fn execute_after_scripts(
        &mut self,
        scripts: &[(&str, &str)],
        program: &ResidualProgram,
    ) -> Result<Value, JsError> {
        self.execute_with_job_drain(program, scripts, true)
    }

    #[inline]
    pub(crate) fn execute_deferred_jobs(
        &mut self,
        program: &ResidualProgram,
    ) -> Result<Value, JsError> {
        self.execute_with_job_drain(program, &[], false)
    }

    pub(crate) fn execute_bare(&mut self, program: &ResidualProgram) -> Result<Value, JsError> {
        if program.functions.is_empty() {
            return Err(JsError::validation("program has no entry function".into()));
        }
        self.check_execution_interrupt()?;
        self.initialize_shared(&Rc::new(program.clone()), builtins::RealmScope::Bare)?;
        self.run_main(program, false)
    }

    pub(in crate::vm) fn execute_with_job_drain(
        &mut self,
        program: &ResidualProgram,
        scripts: &[(&str, &str)],
        drain_jobs: bool,
    ) -> Result<Value, JsError> {
        if program.functions.is_empty() {
            return Err(JsError::validation("program has no entry function".into()));
        }
        self.check_execution_interrupt()?;
        self.initialize(program)?;
        for (source, name) in scripts {
            self.eval_script_source(program, source, name)?;
        }
        self.run_main(program, drain_jobs)
    }

    #[quench_macros::test_visible]
    /// Installs the realm and the host as `execute_deferred_jobs` does, without running the
    /// program: the state a startup snapshot is taken from (`write_snapshot`).
    pub(crate) fn initialize_for_snapshot(
        &mut self,
        program: &ResidualProgram,
    ) -> Result<(), JsError> {
        if program.functions.is_empty() {
            return Err(JsError::validation("program has no entry function".into()));
        }
        self.check_execution_interrupt()?;
        self.initialize(program)
    }

    /// `execute_deferred_jobs` in a VM `restore_snapshot` restored, whose main program is
    /// `program`: the host resumes its installation where the snapshot left it.
    #[inline]
    pub(crate) fn execute_restored(&mut self, program: &ResidualProgram) -> Result<Value, JsError> {
        self.resume_restored()?;
        self.run_main(program, false)
    }

    /// Resumes the host of a VM restored from a run saved at rest (`snapshot_at_rest`), whose
    /// main program has already run: the run continues from the host's own sources.
    #[inline]
    pub(crate) fn resume_restored(&mut self) -> Result<(), JsError> {
        self.check_execution_interrupt()?;
        self.resume_host()
    }

    /// Runs the main program of an installed realm: its module graph, its declarations and
    /// its body, then optionally its jobs.
    pub fn run_main(
        &mut self,
        program: &ResidualProgram,
        drain_jobs: bool,
    ) -> Result<Value, JsError> {
        if program.is_module() {
            self.instantiate_main_module(program)?;
            self.evaluate_program_module_requests(program)?;
        }
        self.instantiate_global_declarations(program)?;
        #[cfg(feature = "profile-memory")]
        self.report_memory_if_enabled("initialized");
        #[cfg(feature = "profile-allocator")]
        self.report_allocator_if_enabled("initialized");
        let root = self.closure(program, 0, Value::NULL)?;
        let this = if program.is_module() {
            Value::UNDEFINED
        } else {
            self.realm.globals
        };
        let result = self.call_root(program, root, this);
        self.finish_main_module(program, &result)?;
        if drain_jobs {
            let jobs = self.drain_jobs(program);
            self.report_execution(program);
            jobs?;
        } else {
            self.report_execution(program);
        }
        result
    }

    #[inline]
    pub(crate) fn finish_deferred_execution(&mut self, program: &ResidualProgram) {
        self.report_execution(program);
    }

    /// The host as its own type (the VM holds it erased).
    #[quench_macros::test_visible]
    #[allow(dead_code)]
    pub(crate) fn host_as<T: Host>(&mut self) -> &mut T {
        crate::host::host_as::<T>(&mut *self.host)
    }

    #[quench_macros::test_visible]
    #[allow(dead_code)]
    pub(crate) fn host_ref<T: Host>(&self) -> &T {
        crate::host::host_ref_as::<T>(&*self.host)
    }

    /// `Runtime::end_for_process_exit`: drops the host, and the program store when its drop
    /// reports, and leaves every other field to the operating system.
    /// # Safety
    /// The VM is never used or dropped again, so each field read here is dropped exactly once
    /// and the rest are never dropped.
    pub(crate) unsafe fn end_for_process_exit(&mut self) {
        let vm = self;
        // SAFETY: per the contract above.
        unsafe {
            if vm.programs.js_jit_diagnostics_enabled() {
                eprintln!("{}", vm.field_site_report());
            }
            crate::fact_stats::report();
            vm.report_byte_census();
            if vm.programs.reports_on_drop() {
                drop(std::ptr::read(&vm.programs));
            }
            drop(std::ptr::read(&vm.host));
        }
    }
}
