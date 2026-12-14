use super::promise::{PromiseRejectionState, PromiseState, RejectionNotification};
use super::*;

impl Vm {
    /// The state of `promise`, or `None` when the value is not a promise.
    pub fn promise_record(&self, promise: Value) -> Option<&super::promise::PromiseRecord> {
        self.heap.promise(promise).map(|promise| &promise.record)
    }

    /// The state and result of `promise`, copied out so the caller can act on the Vm while it
    /// holds them.
    pub(crate) fn promise_settlement(&self, promise: Value) -> Option<(PromiseState, Value)> {
        self.promise_record(promise).map(|record| (record.state(), record.result()))
    }

    /// The state of `promise` for an update; the heap's write barrier logs the promise, so a
    /// minor collection sees the reactions and result stored into an old one.
    pub(super) fn promise_record_mut(
        &mut self,
        promise: Value,
    ) -> Option<&mut super::promise::PromiseRecord> {
        self.heap
            .promise_mut(promise)
            .map(|promise| &mut promise.record)
    }

    /// The state of `promise` for an update, with the rare table its reactions and host context
    /// live in.
    pub(super) fn promise_record_and_rare_mut(
        &mut self,
        promise: Value,
    ) -> Option<(
        &mut super::promise::PromiseRecord,
        &mut crate::heap::PromiseRareTable,
    )> {
        self.heap
            .promise_and_rare_mut(promise)
            .map(|(cell, rare)| (&mut cell.record, rare))
    }

    #[quench_macros::test_visible]
    pub(super) fn is_promise(&self, value: Value) -> bool {
        self.promise_record(value).is_some()
    }

    pub(super) fn observe_promise_rejection(&mut self, promise: Value) {
        let Some(record) = self.promise_record_mut(promise) else {
            return;
        };
        if let Some(notification) = mark_rejection_observed(record, promise) {
            self.realm
                .promise
                .rejection_notifications
                .push_back(notification);
        }
    }

    pub(crate) fn take_promise_rejection_handled_events(
        &mut self,
    ) -> Vec<crate::api::PromiseRejectionEvent> {
        let notifications = std::mem::take(&mut self.realm.promise.rejection_notifications);
        let mut pending = std::collections::VecDeque::new();
        let mut events = Vec::new();
        for notification in notifications {
            let RejectionNotification::Handled(promise) = notification else {
                pending.push_back(notification);
                continue;
            };
            let Some(id) = (|| {
                let record = self.promise_record_mut(promise)?;
                let PromiseRejectionState::HandledReported(id) = record.rejection() else {
                    return None;
                };
                if record.state() != PromiseState::Rejected {
                    return None;
                }
                record.set_rejection(PromiseRejectionState::Handled(id));
                Some(id.get())
            })() else {
                continue;
            };
            events.push(crate::api::PromiseRejectionEvent::Handled {
                id,
                promise: self.root(promise),
            });
        }
        self.realm.promise.rejection_notifications = pending;
        events
    }

    pub(crate) fn take_promise_rejection_unhandled_events(
        &mut self,
    ) -> Vec<crate::api::PromiseRejectionEvent> {
        let notifications = std::mem::take(&mut self.realm.promise.rejection_notifications);
        let mut pending = std::collections::VecDeque::new();
        let mut events = Vec::new();
        for notification in notifications {
            let RejectionNotification::Unhandled(promise) = notification else {
                pending.push_back(notification);
                continue;
            };
            let Some((id, result)) = (|| {
                let record = self.promise_record_mut(promise)?;
                let PromiseRejectionState::AwaitingReport(id) = record.rejection() else {
                    return None;
                };
                if record.state() != PromiseState::Rejected {
                    return None;
                }
                record.set_rejection(PromiseRejectionState::Reporting(id));
                Some((id.get(), record.result()))
            })() else {
                continue;
            };
            events.push(crate::api::PromiseRejectionEvent::Unhandled {
                id,
                promise: self.root(promise),
                reason: self.root(result),
            });
        }
        self.realm.promise.rejection_notifications = pending;
        events
    }

    pub(crate) fn mark_promise_rejection_reported(
        &mut self,
        promise: Value,
    ) -> Result<(), JsError> {
        let Some(record) = self.promise_record_mut(promise) else {
            return Err(JsError("invalid Promise rejection report".into()));
        };
        let PromiseRejectionState::Reporting(id) = record.rejection() else {
            return Err(JsError("Promise rejection was not pending report".into()));
        };
        if record.state() != PromiseState::Rejected {
            return Err(JsError("Promise rejection was not pending report".into()));
        }
        record.set_rejection(PromiseRejectionState::Reported(id));
        Ok(())
    }

    /// Queues the report of `promise`'s rejection with a fresh identifier, unless the host's
    /// settled hook observed it meanwhile.
    fn queue_unhandled_rejection(&mut self, promise: Value) {
        let unobserved = self
            .promise_record(promise)
            .is_some_and(|record| record.rejection() == PromiseRejectionState::Unobserved);
        if !unobserved {
            return;
        }
        let id = self
            .realm
            .promise
            .last_rejection_id
            .checked_add(1)
            .expect("Promise rejection identifier space exhausted");
        self.realm.promise.last_rejection_id = id;
        self.promise_record_mut(promise)
            .expect("settled Promise record remains registered")
            .set_rejection(PromiseRejectionState::AwaitingReport(
                std::num::NonZeroU64::new(id).expect("rejection identifiers start at one"),
            ));
        self.realm
            .promise
            .rejection_notifications
            .push_back(RejectionNotification::Unhandled(promise));
    }

    #[quench_macros::test_visible]
    pub(super) fn promise_settle(
        &mut self,
        p: &ResidualProgram,
        promise: Value,
        state: PromiseState,
        result: Value,
    ) -> Result<(), JsError> {
        let (reactions, notify_unhandled, module_evaluation, host_context) = {
            let Some((record, rare)) = self.promise_record_and_rare_mut(promise) else {
                return Err(JsError("invalid Promise state".into()));
            };
            if record.state() != PromiseState::Pending {
                return Ok(());
            }
            let module_evaluation = record.module_evaluation();
            // Whether to queue the report once the host's settled hook has run, which may
            // observe the rejection first.
            let notify_unhandled = state == PromiseState::Rejected
                && record.rejection() == PromiseRejectionState::Unobserved;
            (
                record.settle(rare, state, result),
                notify_unhandled,
                module_evaluation,
                record.host_context(rare),
            )
        };
        self.realm.promise.async_module_settled |= module_evaluation;
        if let Some(resource) = host_context.get() {
            self.run_promise_settled_hook(promise, result, &reactions, resource)?;
        }
        if notify_unhandled {
            self.queue_unhandled_rejection(promise);
        }
        for reaction in reactions {
            self.enqueue_promise_reaction(p, reaction, state, result);
        }
        Ok(())
    }

    /// The host's settled hook for `promise`. The reactions have left the authoritative record
    /// but are not queued yet; the hook may collect, so their whole payload stays live.
    fn run_promise_settled_hook(
        &mut self,
        promise: Value,
        result: Value,
        reactions: &[super::promise::PromiseReaction],
        resource: crate::HostExecutionContext,
    ) -> Result<(), JsError> {
        let roots =
            std::iter::once(promise)
                .chain(std::iter::once(result))
                .chain(reactions.iter().flat_map(|reaction| {
                    [reaction.on_fulfilled, reaction.on_rejected, reaction.next]
                }))
                .collect::<Vec<_>>();
        self.with_call_roots(roots, |vm| {
            let mut context = crate::NativeContext::new(vm);
            (context.host_statics().promise_settled)(&mut context, resource)
                .map_err(|error| context.finish_error(error))
        })?;
        Ok(())
    }
}

/// Marks the record of `promise` observed, as a reaction or a handled report marks it
/// (`Vm::observe_promise_rejection`): the notification the host is owed, a rejection reported
/// unhandled now being handled, which the caller queues.
pub(super) fn mark_rejection_observed(
    record: &mut super::promise::PromiseRecord,
    promise: Value,
) -> Option<RejectionNotification> {
    match record.rejection() {
        PromiseRejectionState::Unobserved | PromiseRejectionState::AwaitingReport(_) => {
            record.set_rejection(PromiseRejectionState::Observed);
            None
        }
        PromiseRejectionState::Reported(id) => {
            record.set_rejection(PromiseRejectionState::HandledReported(id));
            Some(RejectionNotification::Handled(promise))
        }
        PromiseRejectionState::Reporting(_)
        | PromiseRejectionState::Observed
        | PromiseRejectionState::HandledReported(_)
        | PromiseRejectionState::Handled(_) => None,
    }
}
