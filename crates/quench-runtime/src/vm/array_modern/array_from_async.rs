//! Array modern builtins: array from async.

use super::*;

impl Vm {
    pub(super) fn array_from_async_native(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let promise = self.promise_object()?;
        self.with_call_roots([promise], |vm| {
            if let Err(error) = vm.array_from_async_start(p, promise, this, args) {
                let reason = vm.thrown_value_for(p, error);
                vm.promise_settle(
                    p,
                    promise,
                    super::super::promise::PromiseState::Rejected,
                    reason,
                )?;
            }
            Ok(promise)
        })
    }

    pub(super) fn array_from_async_start(
        &mut self,
        p: &ResidualProgram,
        output: Value,
        constructor: Value,
        args: &[Value],
    ) -> Result<(), JsError> {
        let source = args.first().copied().unwrap_or(Value::UNDEFINED);
        self.require_object_coercible(p, source)?;
        let mapper = args.get(1).copied().filter(|value| !value.is_undefined());
        if mapper.is_some_and(|mapper| !self.is_function(mapper)) {
            return Err(self.type_error(p, "Array.fromAsync mapper is not callable".into()));
        }
        let iterator = match self.get_async_iterator(p, source) {
            Ok(iterator) => Some(iterator),
            Err(error) if error.to_string() == "value is not iterable" => None,
            Err(error) => return Err(error),
        };
        let this_arg = args
            .get(THIS_ARG_ARGUMENT)
            .copied()
            .unwrap_or(Value::UNDEFINED);
        let constructor = if self.is_constructable(constructor) {
            constructor
        } else {
            self.native_value(Native::Array)
        };
        if let Some(iterator) = iterator {
            return self.array_from_async_iterator_start(
                p,
                output,
                constructor,
                iterator,
                mapper,
                this_arg,
            );
        }
        self.array_from_async_array_like_start(p, output, constructor, source, mapper, this_arg)
    }

    /// The start of `Array.fromAsync` over an async iterator: the result is constructed, then the
    /// first step is awaited.
    fn array_from_async_iterator_start(
        &mut self,
        p: &ResidualProgram,
        output: Value,
        constructor: Value,
        iterator: Value,
        mapper: Option<Value>,
        this_arg: Value,
    ) -> Result<(), JsError> {
        let iterator_root = self.core.heap.root(iterator);
        let result = self.construct_value(p, constructor, &[]);
        let iterator = self
            .heap
            .root_value(iterator_root)
            .expect("rooted Array.fromAsync iterator remains live");
        self.core.heap.release_root(iterator_root);
        let result = result?;
        let state = self.new_array_from_async_state(ArrayFromAsyncState {
            output,
            iterator: Some(iterator),
            result,
            mapper,
            this_arg,
            index: 0,
            array_like: None,
            awaiting: ArrayFromAsyncAwait::IteratorStep,
        });
        self.array_from_async_next(p, state)
    }

    /// The start of `Array.fromAsync` over an array-like: its length is read and checked, the
    /// result is constructed with it, then the first element is awaited.
    fn array_from_async_array_like_start(
        &mut self,
        p: &ResidualProgram,
        output: Value,
        constructor: Value,
        source: Value,
        mapper: Option<Value>,
        this_arg: Value,
    ) -> Result<(), JsError> {
        let length_atom = self.atom_state.length_atom;
        let length_value = self.get_property(p, source, length_atom)?;
        let number = self.to_number(p, length_value)?;
        let length = crate::units::to_length(number);
        if length > u32::MAX as usize {
            return Err(self.range_error(
                p,
                "Array.fromAsync array-like length is out of range".into(),
            ));
        }
        let result = self.construct_value(p, constructor, &[Value::number(length as f64)])?;
        let state = self.new_array_from_async_state(ArrayFromAsyncState {
            output,
            iterator: None,
            result,
            mapper,
            this_arg,
            index: 0,
            array_like: Some((source, length)),
            awaiting: ArrayFromAsyncAwait::ArrayLikeValue,
        });
        self.array_from_async_array_like(p, state)
    }

    pub(super) fn new_array_from_async_state(&mut self, state: ArrayFromAsyncState) -> Value {
        let mut roots = vec![
            self.core.heap.root(state.output),
            self.core.heap.root(state.result),
            self.core.heap.root(state.this_arg),
        ];
        roots.extend(state.iterator.map(|value| self.core.heap.root(value)));
        roots.extend(state.mapper.map(|value| self.core.heap.root(value)));
        roots.extend(
            state
                .array_like
                .map(|(value, _)| self.core.heap.root(value)),
        );
        let state_value = self
            .core
            .heap
            .alloc(Cell::ArrayFromAsyncState(Box::new(state)));
        for root in roots {
            self.core.heap.release_root(root);
        }
        state_value
    }

    pub(super) fn array_from_async_next(
        &mut self,
        p: &ResidualProgram,
        state_value: Value,
    ) -> Result<(), JsError> {
        let state_root = self.core.heap.root(state_value);
        let result = (|| {
            let state = self.array_from_async_state(state_value)?;
            let Some(iterator) = state.iterator else {
                return self.array_from_async_array_like(p, state_value);
            };
            let next = self.iterator_next(p, iterator)?;
            let state_value = self
                .heap
                .root_value(state_root)
                .expect("rooted Array.fromAsync state remains live");
            self.array_from_async_await(p, state_value, next, ArrayFromAsyncAwait::IteratorStep)
        })();
        self.core.heap.release_root(state_root);
        result
    }

    pub(super) fn array_from_async_array_like(
        &mut self,
        p: &ResidualProgram,
        state_value: Value,
    ) -> Result<(), JsError> {
        let state_root = self.core.heap.root(state_value);
        let result = (|| {
            let state = self.array_from_async_state(state_value)?;
            let Some((source, length)) = state.array_like else {
                return Err(JsError("Array.fromAsync state has no input source".into()));
            };
            if state.index >= length {
                self.set_array_from_async_length(p, state.result, length)?;
                return self.promise_resolve_value(p, state.output, state.result);
            }
            let value = self.get_index(p, source, Value::number(state.index as f64))?;
            let state_value = self
                .heap
                .root_value(state_root)
                .expect("rooted Array.fromAsync state remains live");
            self.array_from_async_await(p, state_value, value, ArrayFromAsyncAwait::ArrayLikeValue)
        })();
        self.core.heap.release_root(state_root);
        result
    }

    pub(super) fn array_from_async_await(
        &mut self,
        p: &ResidualProgram,
        state_value: Value,
        value: Value,
        awaiting: ArrayFromAsyncAwait,
    ) -> Result<(), JsError> {
        let state_root = self.core.heap.root(state_value);
        if let Some(Cell::ArrayFromAsyncState(state)) = self.core.heap.get_mut(state_value) {
            state.awaiting = awaiting;
        }
        let result = (|| {
            let promise = self.with_call_roots([value], |vm| vm.promise_object())?;
            self.with_call_roots([promise], |vm| {
                vm.promise_resolve_value(p, promise, value)?;
                let state_value = vm
                    .heap
                    .root_value(state_root)
                    .expect("rooted Array.fromAsync continuation remains live");
                let natives = [
                    Native::ArrayFromAsyncFulfilled,
                    Native::ArrayFromAsyncRejected,
                ];
                vm.then_with_natives(p, promise, natives, state_value, ThenCapability::Species)?;
                Ok(())
            })
        })();
        self.core.heap.release_root(state_root);
        result
    }

    pub(super) fn array_from_async_state(
        &self,
        state: Value,
    ) -> Result<ArrayFromAsyncState, JsError> {
        match self.core.heap.get(state) {
            Some(Cell::ArrayFromAsyncState(state)) => Ok(**state),
            _ => Err(JsError(
                "Array.fromAsync continuation state is invalid".into(),
            )),
        }
    }

    pub(in crate::vm) fn array_from_async_reaction(
        &mut self,
        p: &ResidualProgram,
        fulfilled: bool,
        value: Value,
    ) -> Result<Value, JsError> {
        let state_value = self
            .active_native_env()
            .ok_or_else(|| JsError("Array.fromAsync job has no state".into()))?;
        let state = self.array_from_async_state(state_value)?;
        if !fulfilled {
            self.array_from_async_reject(p, state, value);
            return Ok(Value::UNDEFINED);
        }
        if let Err(error) = self.array_from_async_fulfill(p, state_value, state, value) {
            let reason = self.thrown_value_for(p, error);
            self.array_from_async_reject(p, state, reason);
        }
        Ok(Value::UNDEFINED)
    }

    pub(super) fn array_from_async_fulfill(
        &mut self,
        p: &ResidualProgram,
        state_value: Value,
        state: ArrayFromAsyncState,
        value: Value,
    ) -> Result<(), JsError> {
        match state.awaiting {
            ArrayFromAsyncAwait::IteratorStep => {
                if !self.is_object_like(value) {
                    return Err(self.type_error(p, "iterator result is not an object".into()));
                }
                let Some(item) = self.iterator_result_value(p, value)? else {
                    self.set_array_from_async_length(p, state.result, state.index)?;
                    return self.promise_resolve_value(p, state.output, state.result);
                };
                self.array_from_async_map_or_store(p, state_value, state, item)
            }
            ArrayFromAsyncAwait::ArrayLikeValue => {
                self.array_from_async_map_or_store(p, state_value, state, value)
            }
            ArrayFromAsyncAwait::MapperResult => {
                self.create_data_property_or_throw(p, state.result, state.index, value)?;
                self.array_from_async_advance(p, state_value, state)
            }
        }
    }

    pub(super) fn array_from_async_map_or_store(
        &mut self,
        p: &ResidualProgram,
        state_value: Value,
        state: ArrayFromAsyncState,
        value: Value,
    ) -> Result<(), JsError> {
        if let Some(mapper) = state.mapper {
            let mapped = self.call_value(
                p,
                mapper,
                state.this_arg,
                &[value, Value::number(state.index as f64)],
            )?;
            return self.array_from_async_await(
                p,
                state_value,
                mapped,
                ArrayFromAsyncAwait::MapperResult,
            );
        }
        self.create_data_property_or_throw(p, state.result, state.index, value)?;
        self.array_from_async_advance(p, state_value, state)
    }

    pub(super) fn array_from_async_advance(
        &mut self,
        p: &ResidualProgram,
        state_value: Value,
        mut state: ArrayFromAsyncState,
    ) -> Result<(), JsError> {
        state.index += 1;
        if let Some(Cell::ArrayFromAsyncState(current)) = self.core.heap.get_mut(state_value) {
            **current = state;
        }
        if state.iterator.is_some() {
            self.array_from_async_next(p, state_value)
        } else {
            self.array_from_async_array_like(p, state_value)
        }
    }

    pub(super) fn array_from_async_reject(
        &mut self,
        p: &ResidualProgram,
        state: ArrayFromAsyncState,
        reason: Value,
    ) {
        if let Some(iterator) = state.iterator {
            let _ = self.iterator_close(p, iterator);
        }
        let _ = self.promise_settle(
            p,
            state.output,
            super::super::promise::PromiseState::Rejected,
            reason,
        );
    }

    pub(super) fn set_array_from_async_length(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        length: usize,
    ) -> Result<(), JsError> {
        if self.core.heap.array(target).is_some() {
            return Ok(());
        }
        let length_atom = self.atom_state.length_atom;
        let succeeded = self.set_property_with_receiver(
            p,
            target,
            length_atom,
            Value::number(length as f64),
            target,
        )?;
        if succeeded {
            Ok(())
        } else {
            Err(self.type_error(p, "cannot set result length".into()))
        }
    }
}
