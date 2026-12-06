use super::promise::{AggregateMode, AggregateRecord, PromiseJob, PromiseReaction, PromiseState};
use super::*;
use crate::HostExecutionContext;

mod aggregate_combinators;
mod aggregate_input_collection;
mod aggregate_job_runs;
mod job_runners;
mod reaction_settlement;

// The initial remaining element represents iteration still in progress.
const AGGREGATE_ITERATION_SENTINEL: usize = 1;

struct AggregateCapabilityRoots {
    output: RootId,
    resolve: RootId,
    reject: RootId,
}

// Each input owns only its protocol state; values flow directly into the aggregate.
enum AggregateInput {
    Iterable { iterator: RootId, next: RootId },
    Keyed { keys: Vec<RootId>, position: usize },
}

impl Vm {
    /// A promise job's boundary around `body`: the job's realm, which stays current after
    /// it (the job queue decides when to leave it), and the host's job context, entered,
    /// observed before and after the body, and released. The job's values are call roots
    /// for its whole run (`Vm::run_pending_job`).
    fn run_promise_job(
        &mut self,
        realm: Value,
        context: Option<HostExecutionContext>,
        body: impl FnOnce(&mut Self) -> Result<(), JsError>,
    ) -> Result<(), JsError> {
        self.switch_realm_global(realm);
        let context = match context {
            Some(context) => Some(context),
            None => self
                .core
                .host
                .enter_unobserved_job(self.job_queue.unobserved_jobs_entered),
        };
        let Some(context) = context else {
            // The queue's consecutive unobserved jobs share the entry (`Vm::run_job_queue`),
            // and a queue that chains lets the job's await resumption run its next ones.
            self.job_queue.unobserved_jobs_entered = true;
            let chainable = std::mem::replace(
                &mut self.job_queue.chainable_job,
                self.job_queue.queue_chains,
            );
            let outcome = body(self);
            self.job_queue.chainable_job = chainable;
            self.end_unobserved_job();
            return outcome;
        };
        self.run_observed_promise_job(context, body)
    }
}
