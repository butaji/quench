//! iterator protocol: next methods.

use super::*;

impl Vm {
    pub(in crate::vm) fn iterator_next(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.iterator_next_with_args(p, this, &[])
    }

    pub(in crate::vm) fn regexp_string_iterator_next(&mut self, p: &ResidualProgram, this: Value, args: &[Value]) -> Result<Value, JsError> {
        self.branded_iterator_next(p, this, args, |kind| matches!(kind, IteratorKind::RegExpStringMatchAll), "RegExp string iterator")
    }

    pub(in crate::vm) fn string_iterator_next(&mut self, p: &ResidualProgram, this: Value, args: &[Value]) -> Result<Value, JsError> {
        self.branded_iterator_next(p, this, args, |kind| matches!(kind, IteratorKind::String), "String iterator")
    }

    pub(in crate::vm) fn array_iterator_next(&mut self, p: &ResidualProgram, this: Value, args: &[Value]) -> Result<Value, JsError> {
        self.branded_iterator_next(p, this, args, |kind| kind.is_array_iterator(), "Array Iterator")
    }

    /// `%XIteratorPrototype%.next` of the iterators whose kind `brand` accepts: a TypeError
    /// naming `name` for any other receiver.
    pub(super) fn branded_iterator_next(&mut self, p: &ResidualProgram, this: Value, args: &[Value], brand: impl FnOnce(&IteratorKind) -> bool,
        name: &str) -> Result<Value, JsError> {
        if !self.heap.iterator(this).is_some_and(|iterator| brand(&iterator.kind)) {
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
                _ => {
                    let atom = vm.intern_atom("next");
                    let method = vm.get_property(p, this, atom)?;
                    if !vm.is_function(method) {
                        return Err(vm.type_error(p, "iterator next method is not callable".into()));
                    }
                    let result = vm.call_value(p, method, this, args)?;
                    vm.require_iterator_result(p, result)?;
                    return Ok(result);
                }
            };
            if kind == IteratorKind::IntlSegments {
                return layer_hooks::intl_segment_iterator_next(vm, p, this);
            }
            if kind == IteratorKind::Generator {
                return vm.generator_next(p, this, args);
            }
            if kind == IteratorKind::Protocol {
                let next_method = match vm.heap.iterator(this) {
                    Some(IteratorRecord { ext, .. }) if let Some(next_method) = ext.next_method => {
                        next_method
                    }
                    _ => {
                        return Err(vm.type_error(p, "iterator next method is not callable".into()));
                    }
                };
                return vm.call_value(p, next_method, source, &[]);
            }
            if kind == IteratorKind::RegExpStringMatchAll {
                let (input, global, unicode) = match vm.heap.iterator(this) {
                    Some(IteratorRecord { ext, .. }) if let Some(helper) = &ext.helper => {
                        match helper.as_ref() {
                            IteratorHelper::RegExpStringMatchAll {
                                input,
                                global,
                                unicode,
                            } => (*input, *global, *unicode),
                            _ => {
                                return Err(
                                    vm.type_error(p, "invalid RegExp string iterator".into())
                                );
                            }
                        }
                    }
                    _ => return Err(vm.type_error(p, "invalid RegExp string iterator".into())),
                };
                let result = vm.regexp_exec_value(p, source, input)?;
                if result.is_null() {
                    if let Some(IteratorRecord { done, .. }) = vm.heap.iterator_mut(this) {
                        *done = true;
                    }
                    return vm.iterator_result(Value::UNDEFINED, true);
                }
                return vm.with_call_roots([source, result, input], |vm| {
                    if global {
                        let matched_atom = vm.intern_atom("0");
                        let matched = vm.get_property(p, result, matched_atom)?;
                        if vm.coerce_js_string(p, matched)?.units().is_empty() {
                            let last_index_atom = vm.intern_atom("lastIndex");
                            let last_index = vm.get_property(p, source, last_index_atom)?;
                            let index = vm.regexp_to_length_value(p, last_index)?;
                            let units = vm.heap.string(input).expect("the input is a string").units();
                            let next = super::super::regexp::advance_string_index_units(units, index, unicode);
                            vm.set_property_with_program_mode(
                                p,
                                source,
                                last_index_atom,
                                Value::number(next as f64),
                                true,
                            )?;
                        }
                    } else if let Some(IteratorRecord { done, .. }) = vm.heap.iterator_mut(this) {
                        *done = true;
                    }
                    vm.iterator_result(result, false)
                });
            }
            if matches!(
                kind,
                IteratorKind::Map
                    | IteratorKind::Filter
                    | IteratorKind::Take
                    | IteratorKind::Drop
                    | IteratorKind::FlatMap
                    | IteratorKind::Concat
                    | IteratorKind::Zip
            ) {
                return vm.iterator_helper_next(p, this, args);
            }
            if kind == IteratorKind::AsyncGenerator {
                return vm.async_generator_next(p, this, args);
            }
            if kind == IteratorKind::AsyncFromSync {
                let result = vm.iterator_next_with_args(p, source, args)?;
                vm.require_iterator_result(p, result)?;
                return vm.async_from_sync_result(p, this, result, true);
            }
            // Collection iterators skip deleted slots, so they record where they stopped.
            let mut next_position = index + 1;
            let selected = match kind {
                kind if kind.is_array_iterator() => {
                    vm.array_iterator_item(p, this, source, kind, index)?
                }
                _ => vm.collection_iterator_item(kind, source, index).map(|(item, after)| {
                    next_position = after;
                    item
                }),
            };
            let item = selected.map(|item| vm.iterator_item_value(item));
            if let Some(value) = item {
                if !kind.is_array_iterator()
                    && let Some(IteratorRecord {
                        index: low, ext, ..
                    }) = vm.heap.iterator_mut(this)
                {
                    ext.store_position(low, next_position);
                }
                vm.iterator_result(value, false)
            } else {
                if let Some(IteratorRecord { done, source, .. }) = vm.heap.iterator_mut(this) {
                    *done = true;
                    if kind.is_array_iterator() {
                        *source = Value::UNDEFINED;
                    }
                }
                vm.iterator_result(Value::UNDEFINED, true)
            }
        })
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
            IteratorRecord { done: true, .. } => return self.iterator_result(Value::UNDEFINED, true).ok(),
            IteratorRecord {
                source,
                kind: kind @ (IteratorKind::Array | IteratorKind::ArrayValues | IteratorKind::ArrayKeys),
                index,
                ext,
                ..
            } => (*source, *kind, ext.position(*index)),
            _ => return None,
        };
        let array = self.heap.array(source)?;
        if array.has_indexed_descriptors()
            || array.is_arguments_object()
            || self.heap.sparse_length(source).is_some()
        {
            return None;
        }
        let Some(element) = array.elements().get(position) else {
            if let Some(IteratorRecord { done, source, .. }) = self.heap.iterator_mut(iterator) {
                *done = true;
                *source = Value::UNDEFINED;
            }
            return self.iterator_result(Value::UNDEFINED, true).ok();
        };
        if element.is_deleted() {
            return None;
        }
        self.heap.store_iterator_position(iterator, position + 1);
        let value = if kind == IteratorKind::ArrayKeys { Value::number(position as f64) } else { element };
        self.iterator_result(value, false).ok()
    }
}
