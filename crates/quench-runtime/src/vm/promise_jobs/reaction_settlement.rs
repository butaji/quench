//! promise job queue: reaction settlement.

use super::*;

impl Vm {
    pub(in crate::vm) fn enqueue_promise_reaction(
        &mut self,
        _p: &ResidualProgram,
        reaction: PromiseReaction,
        state: PromiseState,
        value: Value,
    ) {
        let handler = if state == PromiseState::Fulfilled {
            reaction.on_fulfilled
        } else {
            reaction.on_rejected
        };
        self.core
            .realm
            .jobs
            .push_back(super::super::PendingJob::Reaction(PromiseJob {
                realm: self.core.realm.globals,
                handler,
                next: reaction.next,
                rejected: state == PromiseState::Rejected,
                value,
                execution_context: reaction.execution_context,
            }));
    }

    /// The body of the reaction job `reaction`, which runs in its realm and job context
    /// (`Vm::run_promise_job`): an await's resumes its activation, any other calls its handler,
    /// and the reaction's derived promise settles with the outcome.
    pub(in crate::vm) fn promise_reaction_body(
        &mut self,
        p: &ResidualProgram,
        reaction: PromiseJob,
    ) -> Result<(), JsError> {
        let value = reaction.value;
        // One look at the handler's await state both tells an await's reaction and gives
        // what it resumes.
        let awaited = self
            .heap
            .await_state(reaction.handler)
            .map(|state| state.pending());
        if awaited.is_none() && !self.is_function(reaction.handler) {
            let state = if reaction.rejected {
                PromiseState::Rejected
            } else {
                PromiseState::Fulfilled
            };
            return self.settle_reaction(p, reaction.next, state, value);
        }
        let called = match awaited {
            Some(pending) => {
                self.resume_queued_await(p, (reaction.handler, pending), reaction.rejected, value)
            }
            // The job's call roots hold the handler and its argument (`Vm::run_pending_job`).
            None => self.call_value_from_frame(p, reaction.handler, Value::UNDEFINED, &[value]),
        };
        let (state, result) = Self::handler_outcome(called)?;
        self.settle_reaction(p, reaction.next, state, result)
    }

    /// The state and value a reaction's handler call settles its derived promise with.
    fn handler_outcome(called: Result<Value, JsError>) -> Result<(PromiseState, Value), JsError> {
        match called {
            Ok(result) => Ok((PromiseState::Fulfilled, result)),
            // Host execution termination is not a guest throw. Return
            // through the outer realm/context cleanup, without
            // rejecting the result capability with undefined.
            Err(error) if error.is_execution_terminated() => Err(error),
            Err(error) => Ok((
                PromiseState::Rejected,
                error.thrown_value().unwrap_or(Value::UNDEFINED),
            )),
        }
    }

    pub(in crate::vm) fn release_job_context(&mut self, context: HostExecutionContext) {
        for root in self.core.host.release_job_context(context) {
            self.core.heap.release_root(root);
        }
    }

    pub(in crate::vm) fn settle_reaction(
        &mut self,
        p: &ResidualProgram,
        next: Value,
        state: PromiseState,
        value: Value,
    ) -> Result<(), JsError> {
        // A reaction without a result capability (an `await`) settles nothing.
        if next.is_undefined() {
            return Ok(());
        }
        // Only a species other than %Promise% leaves a capability (`promise_then`).
        let capabilities = &mut self.core.realm.promise.reaction_capabilities;
        let capability = if capabilities.is_empty() {
            None
        } else {
            capabilities.remove(&next)
        };
        if let Some((resolve, reject)) = capability {
            let settler = if state == PromiseState::Fulfilled {
                resolve
            } else {
                reject
            };
            self.call_value(p, settler, Value::UNDEFINED, &[value])?;
            return Ok(());
        }
        if state == PromiseState::Fulfilled {
            self.promise_resolve_value(p, next, value)
        } else {
            self.promise_settle(p, next, state, value)
        }
    }

    /// Whether `then` is this realm's own %Promise.prototype.then%.
    pub(in crate::vm) fn is_intrinsic_promise_then(&self, then: Value) -> bool {
        matches!(
            self.core.heap.function(then),
            Some(record @ FunctionRecord {
                kind: FunctionKind::Native(Native::PromiseThen),
                ..
            }) if self.record_realm(record) == self.core.realm.globals
        )
    }
}
