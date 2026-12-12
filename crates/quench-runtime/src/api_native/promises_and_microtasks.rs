//! Native context API: promises and microtasks.

use super::*;

impl<'a> NativeContext<'a> {
    /// Check whether a live rooted value has the ECMAScript Promise internal slots.
    pub fn is_promise_rooted(&mut self, root: RootId) -> Result<bool, RootedError> {
        let result = self.vm.embedding_is_promise(root);
        result.map_err(|error| self.error(error))
    }

    /// Allocate an intrinsic pending Promise without invoking guest constructors.
    /// The returned root belongs to this callback frame; retain it for later completion.
    pub fn pending_promise_rooted(&mut self) -> Result<RootId, RootedError> {
        let value = self
            .vm
            .embedding_pending_promise()
            .map_err(|error| self.error(error))?;
        Ok(self.scoped_value(value))
    }

    /// Resolve a genuine Promise through the intrinsic thenable assimilation algorithm.
    /// A settled Promise is unchanged; no public constructor, resolve or then method is used.
    pub fn resolve_promise_rooted(
        &mut self,
        promise: RootId,
        value: RootId,
    ) -> Result<(), RootedError> {
        self.vm
            .embedding_resolve_promise(promise, value)
            .map_err(|error| self.error(error))
    }

    /// Reject a genuine Promise with the exact rooted reason, including undefined.
    pub fn reject_promise_rooted(
        &mut self,
        promise: RootId,
        reason: RootId,
    ) -> Result<(), RootedError> {
        self.vm
            .embedding_reject_promise(promise, reason)
            .map_err(|error| self.error(error))
    }

    /// Observe settlement without then/species access, reactions or a job checkpoint.
    pub fn promise_snapshot_rooted(
        &mut self,
        promise: RootId,
    ) -> Result<Option<PromiseSnapshot>, RootedError> {
        let snapshot = self
            .vm
            .embedding_promise_snapshot(promise)
            .map_err(|error| self.error(error))?;
        Ok(snapshot.map(|snapshot| match snapshot {
            PromiseSnapshot::Pending => PromiseSnapshot::Pending,
            PromiseSnapshot::Fulfilled(value) => {
                PromiseSnapshot::Fulfilled(self.scoped_value(value))
            }
            PromiseSnapshot::Rejected(value) => PromiseSnapshot::Rejected(self.scoped_value(value)),
        }))
    }

    /// Mark the same rejection owner handled that then/await observe.
    pub fn mark_promise_handled_rooted(&mut self, promise: RootId) -> Result<(), RootedError> {
        self.vm
            .embedding_mark_promise_handled(promise)
            .map_err(|error| self.error(error))
    }

    pub fn mark_promise_rejection_reported(&mut self, promise: RootId) -> Result<(), RootedError> {
        let promise = self
            .vm
            .embedding_value(promise)
            .map_err(|error| self.error(error))?;
        self.vm
            .mark_promise_rejection_reported(promise)
            .map_err(|error| self.error(error))
    }

    /// The embedder calls this once after completing the outer job's ticks,
    /// reactions and rejection policy. Never run automatically on C reentry.
    pub fn clear_kept_objects(&mut self) {
        self.vm.clear_kept_objects();
    }

    /// Enqueue a callable in the realm's ECMAScript job queue.
    pub fn queue_microtask_rooted(
        &mut self,
        callback: RootId,
        args: &[RootId],
    ) -> Result<(), RootedError> {
        self.vm
            .embedding_enqueue_job(callback, args)
            .map_err(|error| self.error(error))
    }
}
