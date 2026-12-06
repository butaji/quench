//! Garbage collection: job queue.

use super::*;

impl Vm {
    #[quench_macros::test_visible]
    pub(crate) fn drain_jobs(&mut self, program: &ResidualProgram) -> Result<Value, JsError> {
        self.check_execution_interrupt()?;
        loop {
            self.drain_pending_microtasks(program)?;
            // Async futex completion is an agent task: settle only after the
            // existing microtask queue drains, then run its Promise reactions.
            self.poll_shared_async_waiters(program)?;
            self.advance_static_module_jobs(program)?;
            self.advance_dynamic_import_jobs(program, true)?;
            if self.core.realm.jobs.is_empty() {
                break;
            }
        }
        Ok(Value::UNDEFINED)
    }

    /// Preserve existing internal drains, including recursive promise/module
    /// drains. Only NativeContext checkpoint admission checks the running flag.
    pub(super) fn drain_pending_microtasks(
        &mut self,
        program: &ResidualProgram,
    ) -> Result<Value, JsError> {
        let previous = std::mem::replace(&mut self.job_queue.native_microtask_running, true);
        let result = (|| {
            self.check_execution_interrupt()?;
            self.run_job_queue(program, true, |_| true)?;
            Ok(Value::UNDEFINED)
        })();
        self.job_queue.native_microtask_running = previous;
        result
    }

    /// The VM-wide admission fact shared with native embedder task checkpoints.
    pub(crate) fn native_microtask_checkpoint_is_active(&self) -> bool {
        self.job_queue.native_microtask_running
    }

    /// A native microtask-only checkpoint, with no native agent-task polling.
    pub(crate) fn native_microtask_checkpoint(
        &mut self,
        program: &ResidualProgram,
    ) -> Result<Value, JsError> {
        if self.job_queue.native_microtask_running {
            return Ok(Value::UNDEFINED);
        }
        self.drain_pending_microtasks(program)
    }

    /// Advances the static module jobs a job left pending, in the queue's realm and program
    /// `home` and `home_program`, the agent checkpoint after the queue drains being the one
    /// that loads imports.
    fn advance_queued_static_modules(
        &mut self,
        program: &ResidualProgram,
        home: Value,
        home_program: ProgramId,
    ) -> Result<(), JsError> {
        self.leave_unobserved_jobs();
        self.switch_realm_global(home);
        self.restore_active_program(home_program);
        self.advance_static_module_jobs(program)
    }

    /// Runs queued jobs while `more` holds. A job runs in its realm, and the queue stays
    /// there until work of another realm comes: consecutive jobs of one realm share one
    /// realm entry, and the drain's own realm returns for module advancement, a host job,
    /// and the drain's end, however it ends. The active program is kept the same way: an
    /// await's job leaves its function's program active (`Vm::resume_queued_await`), so
    /// consecutive resumptions of one program switch to it once, and the queue's own program
    /// returns where its realm does. A queue that `chains`, one whose `more` always holds, lets
    /// an await's job run the queue's next await jobs in its lane run (`Vm::chain_next_job`).
    pub(super) fn run_job_queue(
        &mut self,
        program: &ResidualProgram,
        chains: bool,
        more: impl FnMut(&Self) -> bool,
    ) -> Result<(), JsError> {
        let home = self.core.realm.globals;
        let home_program = self.program_state.active_program;
        self.job_queue.job_queue_programs.push(home_program);
        let outer_chains = std::mem::replace(&mut self.job_queue.queue_chains, chains);
        // An enclosing queue's entry stays in place below this queue's own.
        let outer = std::mem::replace(&mut self.job_queue.unobserved_jobs_entered, false);
        let result = self.run_queued_jobs(program, home, home_program, more);
        self.leave_job_queue_realm(home, home_program, outer);
        self.end_job_queue(outer_chains);
        result
    }

    /// Runs the queued jobs while `more` holds, each in the realm and program its kind names.
    fn run_queued_jobs(
        &mut self,
        program: &ResidualProgram,
        home: Value,
        home_program: ProgramId,
        mut more: impl FnMut(&Self) -> bool,
    ) -> Result<(), JsError> {
        while more(self)
            && let Some(job) = self.core.realm.jobs.pop_front()
        {
            self.check_execution_interrupt()?;
            if matches!(job, PendingJob::Call { .. }) {
                self.enter_call_job_realm(home_program);
            }
            self.run_pending_job(program, job, home)?;
            // Static continuations may become ready after a reaction. Import
            // loading waits for the agent checkpoint after this queue drains.
            if self.static_module_jobs_pending() {
                self.advance_queued_static_modules(program, home, home_program)?;
            }
        }
        Ok(())
    }

    /// Leaves an unobserved-job entry and returns the queue's program before a plain call job.
    fn enter_call_job_realm(&mut self, home_program: ProgramId) {
        self.leave_unobserved_jobs();
        self.restore_active_program(home_program);
    }

    /// Leaves the realm and program a queue ran in for its home ones, and its unobserved-job entry.
    fn leave_job_queue_realm(&mut self, home: Value, home_program: ProgramId, outer: bool) {
        self.leave_unobserved_jobs();
        self.job_queue.unobserved_jobs_entered = outer;
        self.switch_realm_global(home);
        self.restore_active_program(home_program);
    }

    /// Pops the program a queue pushed and restores its chaining.
    fn end_job_queue(&mut self, outer_chains: bool) {
        self.job_queue.job_queue_programs.pop();
        self.job_queue.queue_chains = outer_chains;
    }

    /// Makes the innermost running job queue's own program active again, where an await's job
    /// left its function's (`Vm::run_job_queue`): a host's job hooks run in it, as they would
    /// had the job restored it.
    pub(in crate::vm) fn restore_queue_program(&mut self) {
        if let Some(&home) = self.job_queue.job_queue_programs.last() {
            self.restore_active_program(home);
        }
    }

    /// Leaves the context unobserved Promise jobs of the running queue share, if entered: a
    /// host job and module advancement run in the queue's own.
    pub(super) fn leave_unobserved_jobs(&mut self) {
        if std::mem::take(&mut self.job_queue.unobserved_jobs_entered) {
            for root in self.core.host.leave_unobserved_job() {
                self.core.heap.release_root(root);
            }
        }
    }

    /// Runs a job already taken off the queue, leaving its realm current: a finished job
    /// roots nothing, so a drain whose jobs keep enqueueing more holds only the jobs still
    /// pending. A host job runs in the drain's realm `home`.
    pub(super) fn run_pending_job(
        &mut self,
        program: &ResidualProgram,
        job: PendingJob,
        home: Value,
    ) -> Result<(), JsError> {
        let start = self.call_stack.active_call_roots.len();
        job.push_roots(&mut self.call_stack.active_call_roots);
        // A job boundary is a safepoint, as a back edge is: a job may run no loop, so a due
        // collection would otherwise wait while job after job allocates, and the lane, which
        // admits no frameless call while one is due, would push a frame for every call. The
        // job's own values are call roots, and a collection inside its callback, which any
        // back edge makes, is no less possible.
        self.maybe_collect(program);
        let previous = std::mem::replace(&mut self.job_queue.native_microtask_running, true);
        let result = match job {
            PendingJob::Call {
                callback,
                this,
                args,
            } => {
                self.switch_realm_global(home);
                self.call_value(program, callback, this, &args).map(|_| ())
            }
            PendingJob::Reaction(reaction) => self.run_promise_reaction(program, reaction),
            PendingJob::Thenable(thenable) => self.run_thenable_job(program, thenable),
        };
        self.job_queue.native_microtask_running = previous;
        self.call_stack.active_call_roots.truncate(start);
        result
    }

    pub(crate) fn drain_host_jobs(&mut self, program: &ResidualProgram) -> Result<Value, JsError> {
        self.drain_jobs(program)
    }

    pub(crate) fn drain_jobs_until_promise(
        &mut self,
        program: &ResidualProgram,
        promise: Value,
    ) -> Result<(), JsError> {
        loop {
            self.run_job_queue(program, false, |vm| {
                vm.promise_record(promise)
                    .is_some_and(|record| record.state() == PromiseState::Pending)
            })?;
            if self
                .promise_record(promise)
                .is_none_or(|record| record.state() != PromiseState::Pending)
                || !self.core.realm.jobs.is_empty()
            {
                return Ok(());
            }
            self.advance_static_module_jobs(program)?;
            self.advance_dynamic_import_jobs(program, true)?;
            if self.core.realm.jobs.is_empty() {
                return Ok(());
            }
        }
    }
}
