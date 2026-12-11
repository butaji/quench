//! The embedding API's roots and jobs: rooting values, weak host roots, queued jobs, collection and rooted execution.

use super::*;

impl<H: Host> Runtime<H> {
    pub fn root(&mut self, value: Value) -> RootId {
        self.vm.root(value)
    }

    /// A private weak reference is live only while its target remains reachable.
    pub fn host_weak_root_is_live(&self, reference: HostWeakRoot) -> bool {
        self.vm.embedding_host_weak_value(reference.0).is_some()
    }

    pub fn resolve_host_weak_root(&mut self, reference: HostWeakRoot) -> Option<RootId> {
        self.vm
            .embedding_host_weak_value(reference.0)
            .map(|value| self.vm.root(value))
    }

    pub fn release_host_weak_root(&mut self, reference: HostWeakRoot) -> bool {
        self.vm.release_root(reference.0)
    }

    pub fn update_root(&mut self, root: RootId, value: Value) -> bool {
        self.vm.update_root(root, value)
    }

    pub fn release_root(&mut self, root: RootId) -> bool {
        self.vm.release_root(root)
    }

    /// Read a generation-checked persistent handle belonging to this runtime.
    pub fn rooted_value(&self, root: RootId) -> Option<Value> {
        self.vm.root_value(root)
    }

    /// Apply JavaScript truthiness to a live host root without coercion.
    pub fn truthy_rooted(&self, root: RootId) -> Result<bool, JsError> {
        self.vm.embedding_truthy(root)
    }

    /// Check whether a persistent handle still belongs to this runtime.
    pub fn root_is_live(&self, root: RootId) -> bool {
        self.rooted_value(root).is_some()
    }

    /// Queue a callback using only generation-checked persistent roots. The
    /// queue owns the values until `run_jobs` drains them through the VM.
    pub fn enqueue_rooted_job(&mut self, callback: RootId, args: &[RootId]) -> bool {
        let Some(callback) = self.vm.root_value(callback) else {
            return false;
        };
        let Some(args) = args
            .iter()
            .copied()
            .map(|root| self.vm.root_value(root))
            .collect::<Option<Vec<_>>>()
        else {
            return false;
        };
        self.vm.enqueue_job(callback, args);
        true
    }

    fn run_jobs_value(&mut self, program: &ResidualProgram) -> Result<Value, JsError> {
        program
            .validate_unless_proven()
            .map_err(JsError::validation)?;
        self.vm.drain_jobs(program)
    }

    /// Drain queued jobs without exposing a guest handle to the host.
    pub fn run_jobs(&mut self, program: &ResidualProgram) -> Result<(), JsError> {
        self.run_jobs_value(program).map(drop)
    }

    /// Drain queued jobs and retain the completion under a host root.
    pub fn run_jobs_rooted(&mut self, program: &ResidualProgram) -> Result<RootId, JsError> {
        let value = self.run_jobs_value(program)?;
        Ok(self.root(value))
    }

    pub fn format_error(&mut self, program: &ResidualProgram, error: &JsError) -> String {
        self.vm.format_error(program, error)
    }

    /// Force the VM's named GC safepoint. The residual program supplies the
    /// frame root maps used when a host asks for collection between calls.
    pub fn collect(&mut self, program: &ResidualProgram) -> Result<(), JsError> {
        program
            .validate_unless_proven()
            .map_err(JsError::validation)?;
        self.vm.collect_now(program);
        Ok(())
    }

    /// The VM's GC safepoint between calls: a collection runs when the VM's own pacing
    /// makes one due, as at a back edge. A host's event-loop turn, which may run no guest
    /// loop, names it so a due collection does not wait for one.
    pub fn collect_if_due(&mut self, program: &ResidualProgram) -> Result<(), JsError> {
        program
            .validate_unless_proven()
            .map_err(JsError::validation)?;
        self.vm.maybe_collect(program);
        Ok(())
    }

    pub fn compile_and_execute(
        &mut self,
        request: ExecutionRequest<'_>,
    ) -> Result<(), RuntimeError> {
        let program = Engine::compile(request).map_err(RuntimeError::Diagnostics)?;
        self.execute(&program).map_err(RuntimeError::Execution)
    }

    /// Compile, execute, and retain the result under a host-owned root.
    pub fn compile_and_execute_rooted(
        &mut self,
        request: ExecutionRequest<'_>,
    ) -> Result<RootId, RuntimeError> {
        let program = Engine::compile(request).map_err(RuntimeError::Diagnostics)?;
        self.execute_rooted(&program)
            .map_err(RuntimeError::Execution)
    }
}
