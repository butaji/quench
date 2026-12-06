//! promise job queue: job runners.

use super::*;

impl Vm {
    /// Ends an unobserved job in the context the queue's next unobserved jobs share
    /// (`Host::end_unobserved_job`), releasing what the host returns.
    pub(in crate::vm) fn end_unobserved_job(&mut self) {
        for root in self.core.host.end_unobserved_job() {
            self.core.heap.release_root(root);
        }
    }

    /// Runs `body` as a promise job the host observes in `context`: entered, observed before and
    /// after the body, and released (`Vm::run_promise_job`). No await job it runs chains others.
    pub(in crate::vm) fn run_observed_promise_job(
        &mut self,
        context: HostExecutionContext,
        body: impl FnOnce(&mut Self) -> Result<(), JsError>,
    ) -> Result<(), JsError> {
        // The host's hooks run in the queue's program, which an earlier await's job, or this
        // job's own, may have left (`Vm::run_job_queue`).
        self.restore_queue_program();
        let previous = self.core.host.enter_job_context(context);
        let chainable = std::mem::replace(&mut self.job_queue.chainable_job, false);
        let outcome = self
            .promise_job_boundary(Some(context), true)
            .and_then(|()| body(self));
        self.job_queue.chainable_job = chainable;
        self.restore_queue_program();
        let after = self.promise_job_boundary(Some(context), false);
        self.core.host.restore_job_context(previous);
        self.release_job_context(context);
        outcome.and(after)
    }

    /// NewPromiseReactionJob's body for a reaction the queue holds directly.
    pub(in crate::vm) fn run_promise_reaction(
        &mut self,
        p: &ResidualProgram,
        reaction: PromiseJob,
    ) -> Result<(), JsError> {
        self.run_promise_job(reaction.realm, reaction.execution_context.get(), |vm| {
            vm.promise_reaction_body(p, reaction)
        })
    }

    /// NewPromiseResolveThenableJob's body.
    pub(in crate::vm) fn run_thenable_job(
        &mut self,
        p: &ResidualProgram,
        thenable: super::super::promise::ThenableJob,
    ) -> Result<(), JsError> {
        self.run_promise_job(thenable.realm, thenable.execution_context.get(), |vm| {
            if vm.is_intrinsic_promise_then(thenable.then)
                && vm.is_promise(thenable.thenable)
                && (vm.core.realm.promise.reaction_capabilities.is_empty()
                    || !vm
                        .realm
                        .promise
                        .reaction_capabilities
                        .contains_key(&thenable.promise))
            {
                return vm.promise_then_resolving(p, thenable.thenable, thenable.promise);
            }
            let (resolve, reject) = vm.promise_resolving_functions(thenable.promise);
            if let Err(error) =
                vm.call_value(p, thenable.then, thenable.thenable, &[resolve, reject])
            {
                let reason = error.thrown_value().unwrap_or(Value::UNDEFINED);
                vm.call_value(p, reject, Value::UNDEFINED, &[reason])?;
            }
            Ok(())
        })
    }
}
