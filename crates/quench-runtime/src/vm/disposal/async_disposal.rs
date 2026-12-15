//! Async disposal: the `disposeAsync` natives and the walk over a stack's resources that resumes
//! each time an awaited resource settles.

use super::*;
use crate::vm::promise::{PromiseState, ThenCapability};

impl Vm {
    #[inline]
    pub(super) fn stack_dispose_async(
        &mut self,
        p: &ResidualProgram,
        stack: Value,
    ) -> Result<Value, JsError> {
        self.begin_async_disposal(p, stack, Value::DELETED)
    }

    pub(super) fn stack_dispose_async_native(
        &mut self,
        p: &ResidualProgram,
        stack: Value,
    ) -> Result<Value, JsError> {
        if let Err(error) = self.require_async_stack(p, stack) {
            return self.rejected_disposal_promise(p, error);
        }
        self.stack_dispose_async(p, stack)
    }

    #[inline]
    pub(super) fn stack_dispose_async_with_completion(
        &mut self,
        p: &ResidualProgram,
        stack: Value,
        completion: Value,
    ) -> Result<Value, JsError> {
        self.begin_async_disposal(p, stack, completion)
    }

    /// The fulfilled or rejected step of a disposal walk that awaited a resource.
    pub(super) fn async_disposal_settled(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let state = self.active_native_env().unwrap_or(Value::UNDEFINED);
        if native == Native::DisposableStackAsyncDisposalRejected {
            let reason = argument_or_undefined(args, 0);
            self.add_async_disposal_error(p, state, reason)?;
        }
        self.continue_async_disposal(p, state)
    }

    /// A promise rejected with what `error` throws.
    pub(super) fn rejected_disposal_promise(
        &mut self,
        p: &ResidualProgram,
        error: JsError,
    ) -> Result<Value, JsError> {
        let reason = self.thrown_value_for(p, error);
        let promise = self.with_call_roots([reason], |vm| vm.promise_object())?;
        self.promise_settle(p, promise, PromiseState::Rejected, reason)?;
        Ok(promise)
    }

    fn begin_async_disposal(
        &mut self,
        p: &ResidualProgram,
        stack: Value,
        completion: Value,
    ) -> Result<Value, JsError> {
        let Some(values) = self.take_stack_resources(stack)? else {
            return self.disposal_result_promise(p, completion);
        };
        let resource_count = values.len(&self.heap.element_arena);
        let resources = self.heap.alloc_new_array(Self::empty_object(self.proto.array), values);
        let result = self.with_call_roots([resources], |vm| vm.promise_object())?;
        let state = self.heap.alloc_literal_array_from_parts(
            self.proto.array,
            &[&[
                resources,
                Value::number(resource_count as f64),
                completion,
                result,
            ]],
        );
        self.continue_async_disposal(p, state)?;
        Ok(result)
    }

    fn async_disposal_state_value(&self, state: Value, slot: usize) -> Value {
        self.heap
            .array_elements(state)
            .and_then(|elements| elements.get(&self.heap.element_arena, slot))
            .unwrap_or(Value::UNDEFINED)
    }

    fn set_async_disposal_state_value(&mut self, state: Value, slot: usize, value: Value) {
        let Some(mut updated) = self
            .heap
            .array_elements(state)
            .map(|elements| elements.to_vec(&self.heap.element_arena))
        else {
            return;
        };
        updated[slot] = value;
        let fresh = crate::heap::ArrayElements::from_slice(&mut self.heap.element_arena, &updated);
        self.heap.replace_array_elements(state, fresh);
    }

    fn async_disposal_cursor(&self, state: Value) -> usize {
        self.async_disposal_state_value(state, ASYNC_DISPOSAL_CURSOR_SLOT)
            .as_number()
            .expect("async disposal cursor is numeric") as usize
    }

    fn add_async_disposal_error(
        &mut self,
        p: &ResidualProgram,
        state: Value,
        error: Value,
    ) -> Result<(), JsError> {
        let prior = self.async_disposal_state_value(state, ASYNC_DISPOSAL_COMPLETION_SLOT);
        let prior = (!prior.is_deleted()).then_some(prior);
        let completion = self.suppress_disposal_error(p, error, prior)?;
        self.set_async_disposal_state_value(state, ASYNC_DISPOSAL_COMPLETION_SLOT, completion);
        Ok(())
    }

    /// Runs the walk until it awaits a resource or has disposed them all.
    fn continue_async_disposal(
        &mut self,
        p: &ResidualProgram,
        state: Value,
    ) -> Result<Value, JsError> {
        let state_root = self.heap.root(state);
        let result = (|| -> Result<Value, JsError> {
            let state = self
                .heap
                .root_value(state_root)
                .expect("rooted async disposal state remains live");
            loop {
                if self.async_disposal_cursor(state) == 0 {
                    self.settle_async_disposal_result(p, state)?;
                    return Ok(Value::UNDEFINED);
                }
                if self.dispose_next_async_resource(p, state)? {
                    return Ok(Value::UNDEFINED);
                }
            }
        })();
        self.heap.release_root(state_root);
        result
    }

    fn settle_async_disposal_result(
        &mut self,
        p: &ResidualProgram,
        state: Value,
    ) -> Result<(), JsError> {
        let completion = self.async_disposal_state_value(state, ASYNC_DISPOSAL_COMPLETION_SLOT);
        let result = self.async_disposal_state_value(state, ASYNC_DISPOSAL_RESULT_SLOT);
        if completion.is_deleted() {
            self.promise_settle(p, result, PromiseState::Fulfilled, Value::UNDEFINED)
        } else {
            self.promise_settle(p, result, PromiseState::Rejected, completion)
        }
    }

    /// Runs the resource the cursor reaches next, last added first. Returns true when its result is
    /// awaited, which suspends the walk until that promise settles.
    fn dispose_next_async_resource(
        &mut self,
        p: &ResidualProgram,
        state: Value,
    ) -> Result<bool, JsError> {
        let cursor = self.async_disposal_cursor(state) - 1;
        self.set_async_disposal_state_value(
            state,
            ASYNC_DISPOSAL_CURSOR_SLOT,
            Value::number(cursor as f64),
        );
        let resources = self.async_disposal_state_value(state, ASYNC_DISPOSAL_ENTRIES_SLOT);
        let Some(resource_elements) = self.heap.array_elements(resources) else {
            return Err(JsError("DisposableStack entries are invalid".into()));
        };
        let entry = resource_elements.get(&self.heap.element_arena, cursor).expect("resource entry");
        let Some(entry) = self.disposal_entry(entry) else {
            return Ok(false);
        };
        match self.async_disposal_outcome(p, entry)? {
            Err(error) => {
                let error = self.thrown_value_for(p, error);
                self.add_async_disposal_error(p, state, error)?;
                Ok(false)
            }
            Ok(value) if entry.await_result => {
                self.await_async_disposal_entry(p, state, value)?;
                Ok(true)
            }
            Ok(_) => Ok(false),
        }
    }

    fn await_async_disposal_entry(
        &mut self,
        p: &ResidualProgram,
        state: Value,
        value: Value,
    ) -> Result<(), JsError> {
        let promise = self.promise_for_value(p, value)?;
        let natives = [
            Native::DisposableStackAsyncDisposalFulfilled,
            Native::DisposableStackAsyncDisposalRejected,
        ];
        self.then_with_natives(p, promise, natives, state, ThenCapability::Species)?;
        Ok(())
    }

    /// One resource's outcome: the outer error is an invalid entry, the inner one what its call
    /// threw.
    fn async_disposal_outcome(
        &mut self,
        p: &ResidualProgram,
        entry: DisposalEntry,
    ) -> Result<Result<Value, JsError>, JsError> {
        match entry.mode {
            DISPOSAL_AWAIT_MODE => Ok(Ok(Value::UNDEFINED)),
            DISPOSAL_ASYNC_FROM_SYNC_MODE => Ok(self.async_from_sync_disposal(p, entry)),
            _ => self.call_sync_disposal_entry(p, entry),
        }
    }

    /// Calls a sync resource disposed through `await using`: its result is a promise of the call.
    fn async_from_sync_disposal(
        &mut self,
        p: &ResidualProgram,
        entry: DisposalEntry,
    ) -> Result<Value, JsError> {
        let completion = match self.call_value(p, entry.callback, entry.receiver, &[]) {
            Ok(_) => Value::DELETED,
            Err(error) => self.thrown_value_for(p, error),
        };
        self.disposal_result_promise(p, completion)
    }

    fn disposal_result_promise(
        &mut self,
        p: &ResidualProgram,
        completion: Value,
    ) -> Result<Value, JsError> {
        let promise = self.with_call_roots([completion], |vm| vm.promise_object())?;
        let (state, value) = if completion.is_deleted() {
            (PromiseState::Fulfilled, Value::UNDEFINED)
        } else {
            (PromiseState::Rejected, completion)
        };
        self.promise_settle(p, promise, state, value)?;
        Ok(promise)
    }
}
