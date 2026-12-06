//! iterator protocol: array steps.

use super::*;

impl Vm {
    #[quench_macros::test_visible]
    pub(in crate::vm) fn array_iterator_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        source: Value,
    ) -> Result<Value, JsError> {
        let kind = match native {
            Native::ArrayKeys => IteratorKind::ArrayKeys,
            Native::ArrayValues => IteratorKind::ArrayValues,
            Native::ArrayEntries => IteratorKind::ArrayEntries,
            Native::Uint8ArrayKeys => IteratorKind::ArrayKeys,
            Native::Uint8ArrayValues => IteratorKind::ArrayValues,
            Native::Uint8ArrayEntries => IteratorKind::ArrayEntries,
            _ => return Err(JsError("invalid array iterator native".into())),
        };
        let source = if matches!(
            native,
            Native::Uint8ArrayKeys | Native::Uint8ArrayValues | Native::Uint8ArrayEntries
        ) {
            self.validate_typed_array_method(p, native, source)?;
            source
        } else {
            self.box_object_or_type_error(p, source)?
        };
        Ok(self.array_iterator_of(kind, source))
    }

    /// One %ArrayIteratorPrototype%.next step without its result object: the next value, or
    /// `None` once the iterator is (or becomes) done.
    pub(in crate::vm) fn array_iterator_step(
        &mut self,
        p: &ResidualProgram,
        iterator: Value,
    ) -> Result<Option<Value>, JsError> {
        self.with_call_roots([iterator], |vm| {
            let (source, kind, index) = match vm.core.heap.iterator(iterator) {
                Some(IteratorRecord {
                    source,
                    kind,
                    index,
                    done: false,
                    ext,
                    ..
                }) if kind.is_array_iterator() => (*source, *kind, ext.position(*index)),
                _ => return Ok(None),
            };
            match vm.array_iterator_item(p, iterator, source, kind, index)? {
                Some((value, _)) => Ok(Some(value)),
                None => {
                    if let Some(IteratorRecord { done, source, .. }) =
                        vm.core.heap.iterator_mut(iterator)
                    {
                        *done = true;
                        *source = Value::UNDEFINED;
                    }
                    Ok(None)
                }
            }
        })
    }

    /// `is_current_realm_native` of a step's `next` (`StepNative`), proved once: the proof holds
    /// the method's bits, the collection epoch (a slot names the same cell while it is unchanged)
    /// and the realm, so a loop's later steps make three compares instead of reading the method's
    /// record.
    #[inline(always)]
    pub(in crate::vm) fn proved_step_native(&self, method: Value, step: StepNative) -> bool {
        let proof = &self.call_stack.step_native_proofs[step as usize];
        (proof.method.get() == method.to_bits()
            && proof.epoch.get() == self.core.heap.collection_epoch()
            && proof.realm.get() == self.core.realm.globals)
            || self.prove_step_native(method, step)
    }

    #[cold]
    #[inline(never)]
    pub(super) fn prove_step_native(&self, method: Value, step: StepNative) -> bool {
        let native = match step {
            StepNative::ArrayIteratorNext => Native::ArrayIteratorNext,
            StepNative::GeneratorNext => Native::GeneratorNext,
        };
        let proved = self.is_current_realm_native(method, native);
        if proved {
            let proof = &self.call_stack.step_native_proofs[step as usize];
            proof.method.set(method.to_bits());
            proof.epoch.set(self.core.heap.collection_epoch());
            proof.realm.set(self.core.realm.globals);
        }
        proved
    }

    /// Whether `value` is the current realm's `native` function: one installed for this realm,
    /// or one every realm shares (`is_shared_native`).
    /// The shared function itself, the one each realm's prototypes install, answers by its
    /// identity (`is_shared_native_of`) before any read of the function. Any other is proved
    /// once per (function, native) while the realm and the heap's records stay as they were
    /// (`RealmNativeProofs`): a hit is one compare, with no record read.
    #[inline]
    pub(in crate::vm) fn is_current_realm_native(&self, value: Value, native: Native) -> bool {
        if self.is_shared_native_of(value, native)
            || self.lanes.realm_native_proofs.holds(value, native)
        {
            return true;
        }
        let proved = self.prove_current_realm_native(value, native);
        if proved {
            self.lanes.realm_native_proofs.note(value, native);
        }
        proved
    }

    /// `is_current_realm_native` from the function's record.
    pub(super) fn prove_current_realm_native(&self, value: Value, native: Native) -> bool {
        matches!(
            self.core.heap.function(value),
            Some(record @ FunctionRecord {
                kind: FunctionKind::Native(kind),
                ..
            }) if *kind == native
                && (self.record_realm(record) == self.core.realm.globals || self.is_shared_native(value))
        )
    }

    /// Every value a values iterator over a plain array would still yield, taken at once and
    /// leaving the iterator exhausted, when each remaining step is a Get of a present data
    /// element or of a hole nothing fills (`holes_read_undefined`): no indexed descriptors,
    /// sparse elements or arguments mapping. `None` leaves the steps to run one by one.
    pub(in crate::vm) fn take_present_array_values(
        &mut self,
        iterator: Value,
    ) -> Option<Vec<Value>> {
        let Some(IteratorRecord {
            source,
            kind: IteratorKind::Array | IteratorKind::ArrayValues,
            index,
            done: false,
            ext,
            ..
        }) = self.core.heap.iterator(iterator)
        else {
            return None;
        };
        let (source, position) = (*source, ext.position(*index));
        let rest = self.present_values_from(source, position)?;
        if let Some(IteratorRecord { done, source, .. }) = self.core.heap.iterator_mut(iterator) {
            *done = true;
            *source = Value::UNDEFINED;
        }
        Some(rest)
    }

    /// The values of array `source` from `position` on, a hole that nothing fills read as
    /// `undefined`; `None` where indexed descriptors, sparse storage, an arguments mapping or such
    /// a hole leaves the steps to run one by one.
    fn present_values_from(&self, source: Value, position: usize) -> Option<Vec<Value>> {
        let array = self.core.heap.array(source)?;
        if array.has_indexed_descriptors()
            || array.is_arguments_object()
            || self.core.heap.sparse_length(source).is_some()
        {
            return None;
        }
        let elements = array.elements();
        if position > elements.len()
            || (elements
                .range(position..elements.len())
                .any(|value| value.is_deleted())
                && !self.holes_read_undefined(source))
        {
            return None;
        }
        Some(
            elements
                .range(position..elements.len())
                .map(|value| {
                    if value.is_deleted() {
                        Value::UNDEFINED
                    } else {
                        value
                    }
                })
                .collect(),
        )
    }

    /// Whether `method` is this realm's %ArrayIteratorPrototype%.next and `iterator` one of
    /// its array iterators, so a step may run without the call and its result object.
    pub(in crate::vm) fn steps_as_array_iterator(&self, iterator: Value, method: Value) -> bool {
        self.core
            .heap
            .iterator(iterator)
            .is_some_and(|record| record.kind.is_array_iterator())
            && self.proved_step_native(method, StepNative::ArrayIteratorNext)
    }

    /// What a step calling `method` of `iterator` is, from one read of the iterator's record:
    /// this realm's `%ArrayIteratorPrototype%.next` of an array iterator
    /// (`steps_as_array_iterator`), this realm's `Generator.prototype.next` of a generator
    /// that is not running (`steps_as_generator`), or another call.
    #[inline(always)]
    pub fn iteration_step(&self, iterator: Value, method: Value) -> IterationStep {
        match self.core.heap.iterator(iterator) {
            Some(IteratorRecord { kind, .. })
                if kind.is_array_iterator()
                    && self.proved_step_native(method, StepNative::ArrayIteratorNext) =>
            {
                // A keys or entries step makes its value (`Vm::step_array_entry`), as a
                // collection's step does.
                if kind.is_array_values_iterator() {
                    IterationStep::Array
                } else {
                    IterationStep::Collection
                }
            }
            Some(IteratorRecord {
                kind: IteratorKind::Generator,
                ext,
                ..
            }) if ext
                .generator
                .as_ref()
                .is_some_and(|record| !record.is_executing())
                && self.proved_step_native(method, StepNative::GeneratorNext) =>
            {
                IterationStep::Generator
            }
            Some(IteratorRecord { kind, .. })
                if collection_steps::next_native(*kind)
                    .is_some_and(|native| self.is_current_realm_native(method, native)) =>
            {
                IterationStep::Collection
            }
            _ => IterationStep::Call,
        }
    }

    /// Whether a for-of step calling `method` of `iterator` (`iteration_step_in_lane`) is this
    /// realm's `Generator.prototype.next` of a generator that is not running, which the step
    /// resumes in place (`generator_iteration_step`).
    pub fn steps_as_generator(&self, iterator: Value, method: Value) -> bool {
        self.iteration_step(iterator, method) == IterationStep::Generator
    }

    /// The step `steps_as_generator` admits: `next()` of `generator` called as the general
    /// path calls the native `method` (`call_native_guarded`, `call_native`), with a result
    /// only the step's `done` and `value` reads observe (`reused_iterator_result`), or the
    /// delegate's own result a `yield*` passes on.
    pub fn generator_iteration_step(
        &mut self,
        p: &ResidualProgram,
        method: Value,
        generator: Value,
    ) -> Result<Value, JsError> {
        self.as_native_activation(Native::GeneratorNext, method, |vm| {
            vm.check_execution_interrupt()?;
            let step = vm.with_call_roots([generator], |vm| {
                vm.resume_generator_step(p, generator, &[], None)
            })?;
            Ok(match step {
                super::super::generator::GeneratorStep::Yielded(value) => {
                    vm.reused_iterator_result(value, false)
                }
                super::super::generator::GeneratorStep::Done(value) => {
                    vm.reused_iterator_result(value, true)
                }
                super::super::generator::GeneratorStep::Delegated(result) => result,
            })
        })
    }

    pub(super) fn array_iterator_item(
        &mut self,
        p: &ResidualProgram,
        iterator: Value,
        source: Value,
        kind: IteratorKind,
        index: usize,
    ) -> Result<Option<(Value, Option<Value>)>, JsError> {
        self.with_call_roots([source], |vm| {
            if let Some(Cell::TypedArray { buffer, .. }) = vm.core.heap.get(source)
                && (vm.array_buffer_detached(*buffer) || vm.typed_array_out_of_bounds(source))
            {
                return Err(vm.type_error(p, "typed array is out of bounds".into()));
            }
            let typed_length = vm.typed_array_length(source);
            let length = match typed_length {
                Some(length) => length,
                None => vm.array_like_length(p, source)?,
            };
            if index >= length {
                return Ok(None);
            }
            vm.core.heap.store_iterator_position(iterator, index + 1);
            if kind == IteratorKind::ArrayKeys {
                return Ok(Some((Value::number(index as f64), None)));
            }
            let Some(value) = vm.array_step_value(p, source, index, typed_length)? else {
                return Ok(None);
            };
            Ok(match kind {
                IteratorKind::ArrayValues | IteratorKind::Array => Some((value, None)),
                IteratorKind::ArrayEntries => Some((vm.array_index_entry(index, value), None)),
                _ => None,
            })
        })
    }

    /// The element a values step of `source` yields at `index`: a typed array's element, which
    /// is `None` when it has none there, or a plain array's property.
    fn array_step_value(
        &mut self,
        p: &ResidualProgram,
        source: Value,
        index: usize,
        typed_length: Option<usize>,
    ) -> Result<Option<Value>, JsError> {
        match typed_length {
            Some(_) => Ok(self.typed_array_get(source, index)),
            None => self
                .get_index(p, source, Value::number(index as f64))
                .map(Some),
        }
    }

    /// The `[index, value]` entry an entries step yields.
    fn array_index_entry(&mut self, index: usize, value: Value) -> Value {
        self.core.heap.alloc_array(crate::heap::ArrayObject::new(
            Self::empty_object(self.prototypes.array_proto),
            vec![Value::number(index as f64), value],
        ))
    }

    /// CreateIterResultObject: a fresh ordinary object whose `value` and `done` are data
    /// properties, laid out as the literal `{ value, done }`.
    /// One %ArrayIteratorPrototype%.next step of a values iterator over a plain array where
    /// it runs no guest code (`step_present_element`): the element at its position, a hole
    /// no prototype fills read as `undefined` (`Some(Some(_))`), or the iterator done past
    /// the end (`Some(None)`). `None` for a hole some prototype may fill, an exotic or sparse
    /// array, another kind or a done iterator, whose step the native makes.
    pub fn step_present_array_value(&mut self, iterator: Value) -> Option<Option<Value>> {
        let Some(IteratorRecord {
            source,
            kind: IteratorKind::Array | IteratorKind::ArrayValues,
            index,
            done: false,
            ext,
            ..
        }) = self.core.heap.iterator(iterator)
        else {
            return None;
        };
        let (source, position) = (*source, ext.position(*index));
        self.step_present_element(iterator, source, position)
    }

    /// `step_present_array_value` for a step calling `method`, when `method` is the shared
    /// %ArrayIteratorPrototype%.next the native table roots (`NativeTable::get`). That function
    /// is the one `is_current_realm_native(method, ArrayIteratorNext)` admits (`is_shared_native`),
    /// so the check is one compare against the table, with no heap read. Any other `method`
    /// answers `None`, and the caller takes the general dispatch, which makes the full check.
    #[inline(always)]
    pub(in crate::vm) fn array_values_step(
        &mut self,
        iterator: Value,
        method: Value,
    ) -> Option<Option<Value>> {
        if self.core.natives.get(Native::ArrayIteratorNext) != Some(method) {
            return None;
        }
        self.step_present_array_value(iterator)
    }

    /// An iterator result `{ value, done }` whose object no code but the step that reads it
    /// back observes (a `Call` the lane recognises as an iteration step, `iterator_step_miss`):
    /// one object, rewritten by each such step, in place of a fresh one per step.
    pub fn reused_iterator_result(&mut self, value: Value, done: bool) -> Value {
        let result = self.shape_proofs.reused_iterator_result;
        if result.is_undefined() {
            let result = self
                .iterator_result(value, done)
                .expect("an iterator result allocates");
            self.shape_proofs.reused_iterator_result = result;
            return result;
        }
        let done = if done { Value::TRUE } else { Value::FALSE };
        let mut slots = [Value::UNDEFINED; crate::value_vec::INLINE_PROPERTY_COUNT];
        slots[ITERATOR_RESULT_VALUE_SLOT] = value;
        slots[ITERATOR_RESULT_DONE_SLOT] = done;
        self.core.heap.set_leading_properties(result, slots);
        result
    }

    pub fn iterator_result(&mut self, value: Value, done: bool) -> Result<Value, JsError> {
        let prototype = self.realm_object_prototype(self.core.realm.globals);
        // Its two slots are the inline ones, so the header of the realm's prototype and the
        // shape, derived once, makes every result (`Heap::alloc_object_from_header`).
        const _: () = assert!(crate::value_vec::INLINE_PROPERTY_COUNT == 2);
        let header = match self.shape_proofs.iterator_result_header {
            Some((derived_for, header)) if derived_for == prototype => header,
            cached => {
                let shape = match cached {
                    Some((_, header)) => header.shape(),
                    None => {
                        // `ITERATOR_RESULT_VALUE_SLOT` and `ITERATOR_RESULT_DONE_SLOT` name these slots.
                        let atoms = [
                            self.atom_state.runtime_atoms.value,
                            self.atom_state.runtime_atoms.done,
                        ];
                        self.literal_shape(&atoms)
                    }
                };
                let header = crate::heap::InlineObjectHeader::of(prototype, shape);
                self.shape_proofs.iterator_result_header = Some((prototype, header));
                header
            }
        };
        Ok(self.core.heap.alloc_object_from_header(
            header,
            prototype,
            [value, if done { Value::TRUE } else { Value::FALSE }],
        ))
    }
}
