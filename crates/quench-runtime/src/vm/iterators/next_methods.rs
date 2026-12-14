//! iterator protocol: next methods.

use super::*;

impl Vm {
    #[quench_macros::test_visible]
    pub(in crate::vm) fn iterator_next(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.iterator_next_with_args(p, this, &[])
    }

    pub(in crate::vm) fn regexp_string_iterator_next(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.branded_iterator_next(
            p,
            this,
            args,
            |kind| matches!(kind, IteratorKind::RegExpStringMatchAll),
            "RegExp string iterator",
        )
    }

    pub(in crate::vm) fn string_iterator_next(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.branded_iterator_next(
            p,
            this,
            args,
            |kind| matches!(kind, IteratorKind::String),
            "String iterator",
        )
    }

    pub(in crate::vm) fn array_iterator_next(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.branded_iterator_next(
            p,
            this,
            args,
            |kind| kind.is_array_iterator(),
            "Array Iterator",
        )
    }

    /// `%XIteratorPrototype%.next` of the iterators whose kind `brand` accepts: a TypeError
    /// naming `name` for any other receiver.
    pub(super) fn branded_iterator_next(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
        brand: impl FnOnce(&IteratorKind) -> bool,
        name: &str,
    ) -> Result<Value, JsError> {
        if !self
            .heap
            .iterator(this)
            .is_some_and(|iterator| brand(&iterator.kind))
        {
            return Err(self.type_error(p, format!("{name} next called on incompatible receiver")));
        }
        self.iterator_next_with_args(p, this, args)
    }

    pub(in crate::vm) fn iterator_next_with_cached_method(
        &mut self,
        p: &ResidualProgram,
        iterator: Value,
        method: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let (receiver, async_from_sync) = match self.heap.iterator(iterator) {
            Some(IteratorRecord {
                source,
                kind: IteratorKind::AsyncFromSync,
                ..
            }) => (*source, true),
            _ => (iterator, false),
        };
        let result = self.call_value(p, method, receiver, args)?;
        self.require_iterator_result(p, result)?;
        if !async_from_sync {
            return Ok(result);
        }
        self.async_from_sync_result(p, iterator, result, true)
    }

    pub(in crate::vm) fn iterator_next_with_args(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.with_call_roots(std::iter::once(this).chain(args.iter().copied()), |vm| {
            let (source, kind, index) = match vm.heap.iterator(this) {
                Some(IteratorRecord {
                    source,
                    kind,
                    index,
                    done,
                    ext,
                    ..
                }) if !done => (*source, *kind, ext.position(*index)),
                Some(IteratorRecord { done: true, .. }) => {
                    return vm.iterator_result(Value::UNDEFINED, true);
                }
                _ => return vm.iterator_next_unrecorded(p, this, args),
            };
            vm.iterator_next_by_kind(p, this, source, kind, index, args)
        })
    }

    /// `next` of a receiver with no iterator record: its own `next` method is called.
    fn iterator_next_unrecorded(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let atom = self.atom.runtime.next;
        let method = self.get_property(p, this, atom)?;
        if !self.is_function(method) {
            return Err(self.type_error(p, "iterator next method is not callable".into()));
        }
        let result = self.call_value(p, method, this, args)?;
        self.require_iterator_result(p, result)?;
        Ok(result)
    }

    /// One `next` step of the live iterator `this` (`source`, `kind`, `index`), by its kind.
    fn iterator_next_by_kind(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        source: Value,
        kind: IteratorKind,
        index: usize,
        args: &[Value],
    ) -> Result<Value, JsError> {
        if kind == IteratorKind::IntlSegments {
            return layer_hooks::intl_segment_iterator_next(self, p, this);
        }
        if kind == IteratorKind::Generator {
            return self.generator_next(p, this, args);
        }
        if kind == IteratorKind::Protocol {
            return self.protocol_next(p, this, source);
        }
        if kind == IteratorKind::RegExpStringMatchAll {
            return self.regexp_string_step(p, this, source);
        }
        if is_helper_kind(kind) {
            return self.iterator_helper_next(p, this, args);
        }
        if kind == IteratorKind::AsyncGenerator {
            return self.async_generator_next(p, this, args);
        }
        if kind == IteratorKind::AsyncFromSync {
            let result = self.iterator_next_with_args(p, source, args)?;
            self.require_iterator_result(p, result)?;
            return self.async_from_sync_result(p, this, result, true);
        }
        self.iterator_item_step(p, this, source, kind, index)
    }

    /// `next` of a protocol record: the method it recorded, called on its source.
    fn protocol_next(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        source: Value,
    ) -> Result<Value, JsError> {
        let next_method = match self.heap.iterator(this) {
            Some(IteratorRecord { ext, .. }) if let Some(next_method) = ext.next_method => {
                next_method
            }
            _ => {
                return Err(self.type_error(p, "iterator next method is not callable".into()));
            }
        };
        self.call_value(p, next_method, source, &[])
    }

    /// The step of an array or collection iterator: its next item, or done.
    fn iterator_item_step(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        source: Value,
        kind: IteratorKind,
        index: usize,
    ) -> Result<Value, JsError> {
        // Collection iterators skip deleted slots, so they record where they stopped.
        let mut next_position = index + 1;
        let selected = match kind {
            kind if kind.is_array_iterator() => {
                self.array_iterator_item(p, this, source, kind, index)?
            }
            _ => self
                .collection_iterator_item(kind, source, index)
                .map(|(item, after)| {
                    next_position = after;
                    item
                }),
        };
        let item = selected.map(|item| self.iterator_item_value(item));
        if let Some(value) = item {
            if !kind.is_array_iterator()
                && let Some(IteratorRecord {
                    index: low, ext, ..
                }) = self.heap.iterator_mut(this)
            {
                ext.store_position(low, next_position);
            }
            self.iterator_result(value, false)
        } else {
            self.finish_iterator_record(this, kind)
        }
    }

    /// Marks the iterator `this` done, and its step is the done result without a value.
    fn finish_iterator_record(
        &mut self,
        this: Value,
        kind: IteratorKind,
    ) -> Result<Value, JsError> {
        if let Some(IteratorRecord { done, source, .. }) = self.heap.iterator_mut(this) {
            *done = true;
            if kind.is_array_iterator() {
                *source = Value::UNDEFINED;
            }
        }
        self.iterator_result(Value::UNDEFINED, true)
    }

    /// The step of a RegExp string iterator `this` over `source`: the next match, or done.
    fn regexp_string_step(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        source: Value,
    ) -> Result<Value, JsError> {
        let state = self.regexp_string_state(p, this)?;
        let (input, _, _) = state;
        let result = self.regexp_exec_value(p, source, input)?;
        if result.is_null() {
            if let Some(IteratorRecord { done, .. }) = self.heap.iterator_mut(this) {
                *done = true;
            }
            return self.iterator_result(Value::UNDEFINED, true);
        }
        self.with_call_roots([source, result, input], |vm| {
            vm.regexp_string_match_result(p, this, source, result, state)
        })
    }

    /// The input, global and unicode flags of a RegExp string iterator.
    fn regexp_string_state(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<(Value, bool, bool), JsError> {
        match self.heap.iterator(this) {
            Some(IteratorRecord { ext, .. }) if let Some(helper) = &ext.helper => {
                match helper.as_ref() {
                    IteratorHelper::RegExpStringMatchAll {
                        input,
                        global,
                        unicode,
                    } => Ok((*input, *global, *unicode)),
                    _ => Err(self.type_error(p, "invalid RegExp string iterator".into())),
                }
            }
            _ => Err(self.type_error(p, "invalid RegExp string iterator".into())),
        }
    }

    /// The result of a RegExp string iterator's step that found `result`: a global match of
    /// the empty string advances `lastIndex`, and a non-global iterator is done after one.
    fn regexp_string_match_result(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        source: Value,
        result: Value,
        (input, global, unicode): (Value, bool, bool),
    ) -> Result<Value, JsError> {
        if global {
            let matched_atom = self.intern_atom("0");
            let matched = self.get_property(p, result, matched_atom)?;
            if self.coerce_js_string(p, matched)?.units().is_empty() {
                let last_index_atom = self.atom.runtime.last_index;
                let last_index = self.get_property(p, source, last_index_atom)?;
                let index = self.regexp_to_length_value(p, last_index)?;
                let units = self
                    .heap
                    .string(input)
                    .expect("the input is a string")
                    .units();
                let next = super::super::regexp::advance_string_index_units(units, index, unicode);
                self.set_property_with_program_mode(
                    p,
                    source,
                    last_index_atom,
                    Value::number(next as f64),
                    true,
                )?;
            }
        } else if let Some(IteratorRecord { done, .. }) = self.heap.iterator_mut(this) {
            *done = true;
        }
        self.iterator_result(result, false)
    }

    /// %ArrayIteratorPrototype%.next of this realm (`callee`) on a keys or values iterator
    /// over a plain array, where the step runs no guest code: the source has no indexed
    /// descriptors, sparse elements or arguments mapping, so its length is its element count
    /// and the element at the position is a present data value (a hole's Get reaches the
    /// prototype chain). The result object is the general step's (`iterator_result`); `None`
    /// leaves the call to the general path.
    pub fn plain_array_iterator_next(&mut self, callee: Value, iterator: Value) -> Option<Value> {
        if !self.proved_step_native(callee, StepNative::ArrayIteratorNext) {
            return None;
        }
        let (source, kind, position) = match self.heap.iterator(iterator)? {
            IteratorRecord { done: true, .. } => {
                return self.iterator_result(Value::UNDEFINED, true).ok();
            }
            IteratorRecord {
                source,
                kind:
                    kind @ (IteratorKind::Array | IteratorKind::ArrayValues | IteratorKind::ArrayKeys),
                index,
                ext,
                ..
            } => (*source, *kind, ext.position(*index)),
            _ => return None,
        };
        let Some(element) = self.plain_array_element(source, position)? else {
            return self.exhaust_array_iterator(iterator);
        };
        self.heap.store_iterator_position(iterator, position + 1);
        let value = if kind == IteratorKind::ArrayKeys {
            Value::number(position as f64)
        } else {
            element
        };
        self.iterator_result(value, false).ok()
    }

    /// The element at `position` of the plain array `source`, read without guest code: `None`
    /// where the array's descriptors, sparse storage, arguments mapping or a hole leave the step
    /// to the general path, and `Some(None)` past its elements.
    fn plain_array_element(&self, source: Value, position: usize) -> Option<Option<Value>> {
        let array = self.heap.array(source)?;
        if array.has_indexed_descriptors(self.heap.extras_arena())
            || array.is_arguments_object(self.heap.extras_arena())
            || self.heap.sparse_length(source).is_some()
        {
            return None;
        }
        let element = if position < array.element_len(self.heap.extras_arena(), self.heap.element_arena()) {
            array.element_at(position, self.heap.extras_arena(), self.heap.element_arena())
        } else {
            None
        };
        let Some(element) = element else {
            return Some(None);
        };
        (!element.is_deleted()).then_some(Some(element))
    }

    /// The done result of a plain array iterator whose position is past its elements.
    fn exhaust_array_iterator(&mut self, iterator: Value) -> Option<Value> {
        if let Some(IteratorRecord { done, source, .. }) = self.heap.iterator_mut(iterator) {
            *done = true;
            *source = Value::UNDEFINED;
        }
        self.iterator_result(Value::UNDEFINED, true).ok()
    }
}

/// Whether `kind` is a lazy iterator helper, whose `next` is `Vm::iterator_helper_next`.
fn is_helper_kind(kind: IteratorKind) -> bool {
    matches!(
        kind,
        IteratorKind::Map
            | IteratorKind::Filter
            | IteratorKind::Take
            | IteratorKind::Drop
            | IteratorKind::FlatMap
            | IteratorKind::Concat
            | IteratorKind::Zip
    )
}
