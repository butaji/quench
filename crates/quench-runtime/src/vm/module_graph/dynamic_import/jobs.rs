//! The dynamic import job queue: each queued import evaluates its module, then settles its waiter from the module record.

use super::*;

impl Vm {
    #[quench_macros::test_visible]
    pub(in crate::vm) fn advance_dynamic_import_jobs(
        &mut self,
        p: &ResidualProgram,
        allow_evaluation: bool,
    ) -> Result<(), JsError> {
        // Checked at the agent checkpoint: an empty queue has nothing to root or advance.
        if !allow_evaluation || self.core.realm.promise.dynamic_import_jobs.is_empty() {
            return Ok(());
        }
        let jobs = std::mem::take(&mut self.core.realm.promise.dynamic_import_jobs);
        // Taking the batch transfers its roots out of the persistent queue.
        // Keep every waiter and requesting realm alive until its job
        // is settled or transferred back to a queue/module record.
        let roots: Vec<_> = jobs.iter().flat_map(DynamicImportJob::roots).collect();
        self.with_call_roots(roots, |vm| {
            for job in jobs {
                let previous = vm.switch_realm_global(job.realm);
                let result = vm.evaluate_dynamic_import_job(p, job);
                vm.switch_realm_global(previous);
                result?;
            }
            Ok(())
        })
    }

    fn evaluate_dynamic_import_job(
        &mut self,
        p: &ResidualProgram,
        job: DynamicImportJob,
    ) -> Result<(), JsError> {
        let module_type = job.module_type.as_deref().unwrap_or(JAVASCRIPT_MODULE_TYPE);
        if module_type == JAVASCRIPT_MODULE_TYPE
            && let Some(reason) = self.errored_async_cycle_root(&job.cache_key)
        {
            self.promise_settle(p, job.promise, PromiseState::Rejected, reason)?;
            return Ok(());
        }

        if let Some(outcome) = self
            .realm
            .promise
            .modules
            .get(&job.cache_key)
            .map(|record| record.outcome)
            && self.settle_dynamic_import_waiter(p, job.promise, outcome)?
        {
            return Ok(());
        }
        if module_type != JAVASCRIPT_MODULE_TYPE {
            self.evaluate_synthetic_dynamic_import(
                p,
                &job.module,
                module_type,
                crate::bytecode::ModuleRequestPhase::Evaluation,
                job.cache_key,
                job.promise,
            )?;
            return Ok(());
        }
        self.evaluate_static_dynamic_import_job(p, job)
    }

    /// A JavaScript import job: its module evaluates, then the waiter settles from the record.
    fn evaluate_static_dynamic_import_job(
        &mut self,
        p: &ResidualProgram,
        job: DynamicImportJob,
    ) -> Result<(), JsError> {
        let mut active = ModuleEvaluationStack::default();
        // An import starts evaluation; it cannot drain jobs waiting for its own
        // top-level await before the requesting promise has joined the record.
        let (evaluation, _) = self
            .in_dependency_batch(|vm| vm.evaluate_static_module_source(p, job.module, &mut active));
        if let Err(error) = evaluation {
            let reason = self.thrown_value_for(p, error);
            self.promise_settle(p, job.promise, PromiseState::Rejected, reason)?;
            return Ok(());
        }
        let outcome = self
            .realm
            .promise
            .modules
            .get(&job.cache_key)
            .map(|record| record.outcome)
            .unwrap_or(ModuleOutcome::Pending(ModulePhase::Evaluating));
        if !self.settle_dynamic_import_waiter(p, job.promise, outcome)?
            && let Some(record) = self.core.realm.promise.modules.get_mut(&job.cache_key)
        {
            record.add_waiter(job.promise);
        }
        Ok(())
    }

    pub(in crate::vm) fn settle_dynamic_import_waiter(
        &mut self,
        p: &ResidualProgram,
        promise: Value,
        outcome: ModuleOutcome,
    ) -> Result<bool, JsError> {
        match outcome {
            ModuleOutcome::Evaluated(namespace) => {
                self.promise_resolve_value(p, promise, namespace)?
            }
            ModuleOutcome::Errored(reason) => {
                self.promise_settle(p, promise, PromiseState::Rejected, reason)?
            }
            ModuleOutcome::Pending(_) | ModuleOutcome::Deferred(_) => return Ok(false),
        }
        Ok(true)
    }
}
