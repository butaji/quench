//! embedding API: promises.

use super::*;

impl Vm {
    pub(crate) fn embedding_is_promise(&self, root: RootId) -> Result<bool, JsError> {
        self.embedding_has_builtin_brand(root, crate::BuiltinBrand::Promise)
    }

    pub(crate) fn embedding_pending_promise(&mut self) -> Result<Value, JsError> {
        self.promise_object()
    }

    pub(crate) fn embedding_resolve_promise(
        &mut self,
        promise: RootId,
        value: RootId,
    ) -> Result<(), JsError> {
        let promise = self.embedding_value(promise)?;
        let value = self.embedding_value(value)?;
        let state = self
            .promise_record(promise)
            .ok_or_else(|| JsError("value does not have Promise internal slots".into()))?
            .state();
        if state != super::super::promise::PromiseState::Pending {
            return Ok(());
        }
        let program = self.embedding_program()?;
        self.promise_resolve_value(&program, promise, value)
    }

    pub(crate) fn embedding_reject_promise(
        &mut self,
        promise: RootId,
        reason: RootId,
    ) -> Result<(), JsError> {
        let promise = self.embedding_value(promise)?;
        let reason = self.embedding_value(reason)?;
        if !self.is_promise(promise) {
            return Err(JsError("value does not have Promise internal slots".into()));
        }
        let program = self.embedding_program()?;
        self.promise_settle(
            &program,
            promise,
            super::super::promise::PromiseState::Rejected,
            reason,
        )
    }

    pub(crate) fn embedding_promise_snapshot(
        &self,
        root: RootId,
    ) -> Result<Option<crate::PromiseSnapshot<Value>>, JsError> {
        use crate::PromiseSnapshot as Snapshot;
        let value = self.embedding_value(root)?;
        Ok(self
            .promise_record(value)
            .map(|record| match record.state() {
                super::super::promise::PromiseState::Pending => Snapshot::Pending,
                super::super::promise::PromiseState::Fulfilled => {
                    Snapshot::Fulfilled(record.result())
                }
                super::super::promise::PromiseState::Rejected => {
                    Snapshot::Rejected(record.result())
                }
            }))
    }

    pub(crate) fn embedding_mark_promise_handled(&mut self, root: RootId) -> Result<(), JsError> {
        let promise = self.embedding_value(root)?;
        if !self.is_promise(promise) {
            return Err(JsError("value does not have Promise internal slots".into()));
        }
        self.observe_promise_rejection(promise);
        Ok(())
    }
}
