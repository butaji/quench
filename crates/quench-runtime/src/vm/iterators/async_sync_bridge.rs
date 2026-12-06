//! iterator protocol: async sync bridge.

use super::*;

/// The slot of an async-from-sync value's environment that holds whether a rejection closes the iterator.
const ASYNC_FROM_SYNC_CLOSE_SLOT: usize = 2;

impl Vm {
    pub(in crate::vm) fn get_async_iterator(
        &mut self,
        p: &ResidualProgram,
        source: Value,
    ) -> Result<Value, JsError> {
        if let Some(symbol) = self
            .atom_state
            .well_known_symbols
            .get(WellKnownSymbol::AsyncIterator)
        {
            let method = self.get_index(p, source, symbol)?;
            if !method.is_undefined() && !method.is_null() {
                if !self.is_function(method) {
                    return Err(self.type_error(p, "async iterator method is not callable".into()));
                }
                let iterator = self.call_value(p, method, source, &[])?;
                if !self.is_object_like(iterator) {
                    return Err(
                        self.type_error(p, "async iterator method did not return an object".into())
                    );
                }
                return Ok(iterator);
            }
        }
        let iterator = self.get_iterator(p, source)?;
        Ok(self.core.heap.alloc_iterator(IteratorRecord {
            object: Self::empty_object(self.iteration_prototypes.async_from_sync_iterator_proto),
            source: iterator,
            kind: IteratorKind::AsyncFromSync,
            index: 0,
            done: false,
            ext: crate::heap::IteratorExt::default(),
        }))
    }

    pub(in crate::vm) fn async_from_sync_result(
        &mut self,
        p: &ResidualProgram,
        iterator: Value,
        result: Value,
        close_on_rejection: bool,
    ) -> Result<Value, JsError> {
        if !self.is_object_like(result) {
            let error =
                self.type_error(p, "async-from-sync iterator result is not an object".into());
            return self.async_from_sync_reject(p, iterator, error, close_on_rejection);
        }
        let (done, value) = match self.sync_result_parts(p, result) {
            Ok(parts) => parts,
            Err(error) => {
                return self.async_from_sync_reject(p, iterator, error, close_on_rejection);
            }
        };
        let value_promise = match self.promise_for_value(p, value) {
            Ok(promise) => promise,
            Err(error) => {
                return self.async_from_sync_reject(p, iterator, error, close_on_rejection);
            }
        };
        let env = self.async_from_sync_env(done, iterator, close_on_rejection);
        let natives = [
            Native::AsyncFromSyncValue,
            Native::AsyncFromSyncValueRejected,
        ];
        self.then_with_natives(
            p,
            value_promise,
            natives,
            env,
            super::super::promise::ThenCapability::Resolving,
        )
    }

    /// The `done` flag and the `value` of a sync iterator result, read in that order.
    fn sync_result_parts(
        &mut self,
        p: &ResidualProgram,
        result: Value,
    ) -> Result<(bool, Value), JsError> {
        let done_atom = self.atom_state.runtime_atoms.done;
        let done = self.get_property(p, result, done_atom)?;
        let done = self.truthy(done);
        let value_atom = self.atom_state.runtime_atoms.value;
        let value = self.get_property(p, result, value_atom)?;
        Ok((done, value))
    }

    fn async_from_sync_env(
        &mut self,
        done: bool,
        iterator: Value,
        close_on_rejection: bool,
    ) -> Value {
        self.core.heap.alloc_array(crate::heap::ArrayObject::new(
            Self::empty_object(self.prototypes.array_proto),
            vec![
                if done { Value::TRUE } else { Value::FALSE },
                iterator,
                if close_on_rejection {
                    Value::TRUE
                } else {
                    Value::FALSE
                },
            ],
        ))
    }

    pub(in crate::vm) fn async_from_sync_value(
        &mut self,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let value = args.first().copied().unwrap_or(Value::UNDEFINED);
        let env = self.active_native_env().unwrap_or(Value::UNDEFINED);
        let (done, iterator) =
            self.core
                .heap
                .array_elements(env)
                .map_or((false, Value::UNDEFINED), |elements| {
                    (
                        elements.first().is_some_and(|done| self.truthy(done)),
                        elements.get(1).unwrap_or(Value::UNDEFINED),
                    )
                });
        if done && let Some(IteratorRecord { done, .. }) = self.core.heap.iterator_mut(iterator) {
            *done = true;
        }
        self.iterator_result(value, done)
    }

    pub(in crate::vm) fn async_from_sync_value_rejected(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let reason = args.first().copied().unwrap_or(Value::UNDEFINED);
        let env = self.active_native_env().unwrap_or(Value::UNDEFINED);
        let (iterator, close_on_rejection) =
            self.core
                .heap
                .array_elements(env)
                .map_or((Value::UNDEFINED, false), |elements| {
                    (
                        elements.get(1).unwrap_or(Value::UNDEFINED),
                        elements
                            .get(ASYNC_FROM_SYNC_CLOSE_SLOT)
                            .is_some_and(|close| self.truthy(close)),
                    )
                });
        if close_on_rejection {
            let _ = self.iterator_close(p, iterator);
            if let Some(IteratorRecord { done, .. }) = self.core.heap.iterator_mut(iterator) {
                *done = true;
            }
        }
        Err(JsError::thrown(
            reason,
            "async-from-sync value rejected".into(),
        ))
    }

    pub(super) fn async_from_sync_reject(
        &mut self,
        p: &ResidualProgram,
        iterator: Value,
        error: JsError,
        close: bool,
    ) -> Result<Value, JsError> {
        if close {
            let _ = self.iterator_close(p, iterator);
            if let Some(IteratorRecord { done, .. }) = self.core.heap.iterator_mut(iterator) {
                *done = true;
            }
        }
        let reason = error
            .thrown_value()
            .unwrap_or_else(|| self.core.heap.alloc(Cell::Error(error.into_message())));
        let promise = self.with_call_roots([reason], |vm| vm.promise_object())?;
        self.promise_settle(p, promise, PromiseState::Rejected, reason)?;
        Ok(promise)
    }
}
