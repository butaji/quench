//! Stack operations: adding resources, moving a stack, and synchronous disposal.

use super::*;

impl Vm {
    pub(super) fn stack_use(
        &mut self,
        p: &ResidualProgram,
        stack: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let value = argument_or_undefined(args, 0);
        if is_nullish(value) {
            return Ok(value);
        }
        if !self.is_object_like(value) {
            return Err(self.type_error(p, "using value is not an object".into()));
        }
        let symbol = self
            .well_known_symbols
            .get(WellKnownSymbol::Dispose)
            .ok_or_else(|| JsError("Symbol.dispose is unavailable".into()))?;
        let callback = self.get_index(p, value, symbol)?;
        if !self.is_function(callback) {
            return Err(self.type_error(p, "dispose method is not callable".into()));
        }
        self.push_stack_entry(stack, callback, value, DISPOSAL_USE_MODE, false)?;
        Ok(value)
    }

    pub(super) fn stack_use_async(
        &mut self,
        p: &ResidualProgram,
        stack: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let value = argument_or_undefined(args, 0);
        if is_nullish(value) {
            self.push_stack_entry(
                stack,
                Value::UNDEFINED,
                Value::UNDEFINED,
                DISPOSAL_AWAIT_MODE,
                true,
            )?;
            return Ok(value);
        }
        if !self.is_object_like(value) {
            return Err(self.type_error(p, "await using value is not an object".into()));
        }
        let (callback, mode) = self.async_dispose_method(p, value)?;
        if !self.is_function(callback) {
            return Err(self.type_error(p, "async dispose method is not callable".into()));
        }
        self.push_stack_entry(stack, callback, value, mode, true)?;
        Ok(value)
    }

    /// The method `await using` calls on `value`: its `Symbol.asyncDispose` method, else its
    /// `Symbol.dispose` method, which is adapted to be awaited.
    fn async_dispose_method(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<(Value, i32), JsError> {
        let async_symbol = self
            .well_known_symbols
            .get(WellKnownSymbol::AsyncDispose)
            .ok_or_else(|| JsError("Symbol.asyncDispose is unavailable".into()))?;
        let dispose_symbol = self
            .well_known_symbols
            .get(WellKnownSymbol::Dispose)
            .ok_or_else(|| JsError("Symbol.dispose is unavailable".into()))?;
        let callback = self.get_index(p, value, async_symbol)?;
        if !is_nullish(callback) {
            return Ok((callback, DISPOSAL_USE_MODE));
        }
        let sync_callback = self.get_index(p, value, dispose_symbol)?;
        Ok((sync_callback, DISPOSAL_ASYNC_FROM_SYNC_MODE))
    }

    pub(super) fn stack_adopt(
        &mut self,
        p: &ResidualProgram,
        stack: Value,
        args: &[Value],
        await_result: bool,
    ) -> Result<Value, JsError> {
        let value = argument_or_undefined(args, 0);
        let callback = argument_or_undefined(args, 1);
        if !self.is_function(callback) {
            return Err(self.type_error(p, "DisposableStack.adopt callback is not callable".into()));
        }
        self.push_stack_entry(stack, callback, value, DISPOSAL_ADOPT_MODE, await_result)?;
        Ok(value)
    }

    pub(super) fn stack_defer(
        &mut self,
        p: &ResidualProgram,
        stack: Value,
        args: &[Value],
        await_result: bool,
    ) -> Result<Value, JsError> {
        let callback = argument_or_undefined(args, 0);
        if !self.is_function(callback) {
            return Err(self.type_error(p, "DisposableStack.defer callback is not callable".into()));
        }
        self.push_stack_entry(
            stack,
            callback,
            Value::UNDEFINED,
            DISPOSAL_DEFER_MODE,
            await_result,
        )?;
        Ok(Value::UNDEFINED)
    }

    fn push_stack_entry(
        &mut self,
        stack: Value,
        callback: Value,
        value: Value,
        mode: i32,
        await_result: bool,
    ) -> Result<(), JsError> {
        let entries = self.stack_entries(stack)?;
        let entry = self.heap.alloc_new_array(
            Self::empty_object(self.proto.array),
            vec![
                callback,
                value,
                Value::integer(mode),
                Value::boolean(await_result),
            ],
        );
        let Some((elements, arena)) = self.heap.array_elements_mut(entries) else {
            return Err(JsError("DisposableStack entries are invalid".into()));
        };
        let mut values = elements.to_vec(arena);
        values.push(entry);
        let fresh = crate::heap::ArrayElements::from_slice(arena, &values);
        std::mem::replace(elements, fresh).release(arena);
        Ok(())
    }

    pub(super) fn stack_move(
        &mut self,
        p: &ResidualProgram,
        stack: Value,
        async_stack: bool,
    ) -> Result<Value, JsError> {
        self.require_open_stack(p, stack)?;
        let entries = self.stack_entries(stack)?;
        let moved = {
            let Some((elements, arena)) = self.heap.array_elements_mut(entries) else {
                return Err(JsError("DisposableStack entries are invalid".into()));
            };
            let values = elements.to_vec(arena);
            std::mem::replace(elements, crate::heap::ArrayElements::EMPTY).release(arena);
            values
        };
        let disposed_atom = self.intern_atom(DISPOSED);
        self.set_property(stack, disposed_atom, Value::TRUE)?;
        let constructor = self.native_value(if async_stack {
            Native::AsyncDisposableStack
        } else {
            Native::DisposableStack
        });
        let prototype_atom = self.prototype_atom();
        let prototype = self
            .own_property(constructor, prototype_atom)
            .unwrap_or(self.proto.object);
        self.alloc_disposal_stack(prototype, moved, async_stack)
    }

    #[inline]
    pub(super) fn stack_dispose(
        &mut self,
        p: &ResidualProgram,
        stack: Value,
    ) -> Result<Value, JsError> {
        self.stack_dispose_resources(p, stack, None)
    }

    #[inline]
    pub(super) fn stack_dispose_with_completion(
        &mut self,
        p: &ResidualProgram,
        stack: Value,
        completion: Value,
    ) -> Result<Value, JsError> {
        self.stack_dispose_resources(p, stack, Some(completion))
    }

    /// Disposes the resources of `stack` last added first. A throw from one becomes the completion
    /// the next one's error suppresses; `completion` is the completion the caller already has.
    fn stack_dispose_resources(
        &mut self,
        p: &ResidualProgram,
        stack: Value,
        mut completion: Option<Value>,
    ) -> Result<Value, JsError> {
        let Some(values) = self.take_stack_resources(stack)? else {
            return completed_disposal(completion);
        };
        for entry in values.into_iter().rev() {
            let Some(entry) = self.disposal_entry(entry) else {
                continue;
            };
            if let Err(error) = self.call_sync_disposal_entry(p, entry)? {
                let error = self.thrown_value_for(p, error);
                completion = Some(self.suppress_disposal_error(p, error, completion)?);
            }
        }
        completed_disposal(completion)
    }

    /// Marks `stack` disposed and takes its resources, or `None` when it was disposed already.
    pub(super) fn take_stack_resources(
        &mut self,
        stack: Value,
    ) -> Result<Option<Vec<Value>>, JsError> {
        let disposed_atom = self.intern_atom(DISPOSED);
        if self.truthy(
            self.own_property(stack, disposed_atom)
                .unwrap_or(Value::FALSE),
        ) {
            return Ok(None);
        }
        self.set_property(stack, disposed_atom, Value::TRUE)?;
        let entries = self.stack_entries(stack)?;
        let Some((elements, arena)) = self.heap.array_elements_mut(entries) else {
            return Err(JsError("DisposableStack entries are invalid".into()));
        };
        let values = elements.to_vec(arena);
        std::mem::replace(elements, crate::heap::ArrayElements::EMPTY).release(arena);
        Ok(Some(values))
    }

    fn stack_entries(&mut self, stack: Value) -> Result<Value, JsError> {
        let atom = self.intern_atom(ENTRIES);
        self.own_property(stack, atom)
            .filter(|value| self.heap.array(*value).is_some())
            .ok_or_else(|| JsError("DisposableStack entries are invalid".into()))
    }
}

/// The result of a disposal that finished with `completion`: a throw when there is one.
fn completed_disposal(completion: Option<Value>) -> Result<Value, JsError> {
    completion.map_or(Ok(Value::UNDEFINED), |value| {
        Err(JsError::thrown(value, "Error".into()))
    })
}
