//! indexed array builtins: callback iteration.

use super::*;

impl ArrayIteration {
    /// Whether this is a typed array's filter, which keeps the elements its callback accepts
    /// and makes its result from them at the end.
    fn typed_filter(&self) -> bool {
        self.typed_array && self.native == Native::ArrayFilter
    }
}

impl Vm {
    #[quench_macros::test_visible]
    pub(in crate::vm) fn array_callback_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        if this.is_null() || this.is_undefined() {
            return Err(self.expected_error(p, Expected::ArrayCallbackReceiverIsNullish));
        }
        let this = self.box_object_or_type_error(p, this)?;
        let length = self.array_like_length(p, this)?;
        self.array_callback_with_length(p, native, this, args, length, false)
    }

    pub(in crate::vm) fn typed_array_callback_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let Some(Cell::TypedArray { buffer, .. }) = self.heap.get(this) else {
            return Err(self.expected_error(p, Expected::TypedArrayCallbackReceiverIsInvalid));
        };
        if self.typed_array_out_of_bounds(this) || self.array_buffer_detached(*buffer) {
            return Err(self.expected_error(p, Expected::TypedArrayCallbackReceiverIsInvalid));
        }
        let length = self.typed_array_length(this).unwrap_or(0);
        self.array_callback_with_length(p, native, this, args, length, true)
    }

    pub(super) fn array_callback_with_length(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
        length: usize,
        typed_array: bool,
    ) -> Result<Value, JsError> {
        let mut iteration = if step_rules::takes_accumulator(Kind::of(native)) {
            self.array_reduce_iteration(p, native, this, args, length, typed_array)?
        } else {
            self.array_visit_iteration(p, native, this, args, length, typed_array)?
        };
        self.array_iteration_run(p, &mut iteration)
    }

    /// The callback argument of an array callback method, which must be callable.
    fn array_callback_argument(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let callback = args.first().copied().unwrap_or(Value::UNDEFINED);
        if !self.is_function(callback) {
            return Err(self.expected_error(p, Expected::ArrayCallbackIsNotCallable));
        }
        Ok(callback)
    }

    /// The iteration of a reducer, whose accumulator is its initial value or else its first
    /// present element.
    fn array_reduce_iteration(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
        length: usize,
        typed_array: bool,
    ) -> Result<ArrayIteration, JsError> {
        let callback = self.array_callback_argument(p, args)?;
        let mut iteration = ArrayIteration::new(
            native,
            this,
            callback,
            Value::UNDEFINED,
            Value::UNDEFINED,
            false,
            typed_array,
            length,
        );
        iteration.result = match args.get(1) {
            Some(initial) => *initial,
            None => self
                .array_first_present(p, &mut iteration)?
                .ok_or_else(|| {
                    self.expected_error(p, Expected::ReduceOfEmptyArrayWithNoInitialValue)
                })?,
        };
        Ok(iteration)
    }

    /// The iteration of an array callback method that visits each element with its callback:
    /// its fresh result where ArrayCreate made one, else the result the species made.
    fn array_visit_iteration(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
        length: usize,
        typed_array: bool,
    ) -> Result<ArrayIteration, JsError> {
        let callback = self.array_callback_argument(p, args)?;
        let this_arg = args.get(1).copied().unwrap_or(Value::UNDEFINED);
        let fresh = if typed_array {
            None
        } else {
            self.fresh_array_iteration(native, this, callback, this_arg, length)
        };
        if let Some(iteration) = fresh {
            return Ok(iteration);
        }
        let result = match native {
            Native::ArrayMap if typed_array => {
                self.typed_array_species_create_for_writing(p, this, length)?
            }
            Native::ArrayMap => self.array_species_create(p, this, length)?,
            Native::ArrayFilter if !typed_array => self.array_species_create(p, this, 0)?,
            _ => Value::UNDEFINED,
        };
        Ok(ArrayIteration::new(
            native,
            this,
            callback,
            this_arg,
            result,
            false,
            typed_array,
            length,
        ))
    }

    /// The iteration of an array callback method whose result, if it makes one, ArrayCreate
    /// makes, unreachable from guest code until it is returned, so its elements are stored as
    /// its own dense storage (`store_fresh_array_element`): a map's over a dense receiver,
    /// which bounds its length, or a filter's. `None` where the species makes the result.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn fresh_array_iteration(
        &mut self,
        native: Native,
        this: Value,
        callback: Value,
        this_arg: Value,
        length: usize,
    ) -> Option<ArrayIteration> {
        let result = match native {
            Native::ArrayMap | Native::ArrayFilter if !self.array_species_is_array_create(this) => {
                return None;
            }
            Native::ArrayMap
                if self
                    .heap
                    .array_elements(this)
                    .is_some_and(|elements| elements.len(self.heap.element_arena()) == length) =>
            {
                self.hole_array(length)
            }
            Native::ArrayMap => return None,
            Native::ArrayFilter => self.hole_array(0),
            _ => Value::UNDEFINED,
        };
        Some(ArrayIteration::new(
            native, this, callback, this_arg, result, true, false, length,
        ))
    }

    /// The loop of an array callback method from `iteration`'s next element to its end,
    /// with a callback prepared for its calls (`Vm::with_prepared_callback`): the native's
    /// own loop, and the continuation of one a lane began (`ArrayIteration`).
    pub fn array_iteration_run(
        &mut self,
        p: &ResidualProgram,
        iteration: &mut ArrayIteration,
    ) -> Result<Value, JsError> {
        // The receiver may be a wrapper only this loop holds; a reducer's accumulator, its
        // result, changes with each step.
        // Held on the call roots (`active_call_roots`), not the root table: the loop is one
        // native scope, so the two slots are a push and a truncate, and the result's per-step
        // update an indexed store, where the table cost an insert, a remove and a slot lookup
        // per update. Everything the loop's callbacks push above them they truncate again.
        let roots = self.active.call_roots.len();
        self.active
            .call_roots
            .extend_from_slice(&[iteration.receiver, iteration.result]);
        let mut filtered_value_roots = Vec::new();
        let outcome =
            self.with_prepared_callback(iteration.callback, iteration.this_arg, |vm, prepared| {
                vm.array_iteration_elements(
                    p,
                    prepared,
                    iteration,
                    roots,
                    &mut filtered_value_roots,
                )
            });
        self.active.call_roots.truncate(roots);
        for root in filtered_value_roots {
            self.heap.release_root(root);
        }
        outcome
    }

    /// The elements of `iteration` from its next one to its end, each through its callback
    /// (`array_iteration_element`), then a typed filter's result of the kept elements.
    fn array_iteration_elements(
        &mut self,
        p: &ResidualProgram,
        prepared: &mut PreparedCallback,
        iteration: &mut ArrayIteration,
        roots: usize,
        filtered_value_roots: &mut Vec<crate::heap::RootId>,
    ) -> Result<Value, JsError> {
        let (this, typed_array) = (iteration.receiver, iteration.typed_array);
        let visits_holes = step_rules::visits_holes(Kind::of(iteration.native));
        while let Some(index) = iteration.advance() {
            let key = Value::length(index);
            let Some(value) = self.array_step_element(p, this, key, typed_array, visits_holes)?
            else {
                continue;
            };
            if let Some(done) = self.array_iteration_element(
                p,
                prepared,
                iteration,
                (index, key, value),
                roots,
                filtered_value_roots,
            )? {
                return Ok(done);
            }
        }
        if !iteration.typed_filter() {
            return Ok(iteration.completion());
        }
        self.array_typed_filter_result(p, this, filtered_value_roots)
    }

    /// The element a callback step reads at `key`, or `None` for an absent element the step
    /// skips. A present dense element is an own data property: HasProperty holds and Get reads
    /// it, observing nothing.
    fn array_step_element(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        key: Value,
        typed_array: bool,
        visits_holes: bool,
    ) -> Result<Option<Value>, JsError> {
        match self.dense_array_element(this, key) {
            Some(value) if !typed_array => Ok(Some(value)),
            _ => {
                if !typed_array && !visits_holes && !self.has_property(p, this, key)? {
                    return Ok(None);
                }
                self.get_index(p, this, key).map(Some)
            }
        }
    }

    /// The step of one element `(index, key, value)` of `iteration`: its callback's call, then
    /// the result's store, or for a typed filter the root of each kept element. `Some` is the
    /// method's value where the step ends the iteration.
    fn array_iteration_element(
        &mut self,
        p: &ResidualProgram,
        prepared: &mut PreparedCallback,
        iteration: &mut ArrayIteration,
        (index, key, value): (usize, Value, Value),
        roots: usize,
        filtered_value_roots: &mut Vec<crate::heap::RootId>,
    ) -> Result<Option<Value>, JsError> {
        let mapped = self.call_array_callback(p, prepared, iteration, value, key)?;
        if iteration.typed_filter() {
            if self.truthy(mapped) {
                filtered_value_roots.push(self.heap.root(value));
            }
            return Ok(None);
        }
        if let Some(done) = self.array_iteration_apply(p, iteration, index, value, mapped)? {
            return Ok(Some(done));
        }
        self.active.call_roots[roots + 1] = iteration.result;
        Ok(None)
    }

    /// The typed array a typed filter makes from its kept elements, whose roots are `kept`.
    fn array_typed_filter_result(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        kept: &[crate::heap::RootId],
    ) -> Result<Value, JsError> {
        let target = self.typed_array_species_create_for_writing(p, this, kept.len())?;
        let target_root = self.heap.root(target);
        let result = kept.iter().enumerate().try_for_each(|(index, value_root)| {
            let value = self.heap.root_value(*value_root).unwrap();
            self.typed_array_set(p, target, index, value).map(drop)
        });
        self.heap.release_root(target_root);
        result.map(|()| target)
    }

    /// The callback's call of `iteration` for the element `value` at `key`: passed the element,
    /// the key and the array, after a reducer's accumulator.
    pub(super) fn call_array_callback(
        &mut self,
        p: &ResidualProgram,
        prepared: &mut PreparedCallback,
        iteration: &ArrayIteration,
        value: Value,
        key: Value,
    ) -> Result<Value, JsError> {
        let this = iteration.receiver;
        if step_rules::takes_accumulator(Kind::of(iteration.native)) {
            self.call_prepared(p, prepared, &[iteration.result, value, key, this])
        } else {
            self.call_prepared(p, prepared, &[value, key, this])
        }
    }

    /// The step of an array callback method after its callback returned `mapped` for the
    /// element `value` at `index`: the result's element stored, or the method's value where
    /// the step ends it (a `some`, `every` or `find*` answer).
    pub(in crate::vm) fn array_iteration_apply(
        &mut self,
        p: &ResidualProgram,
        iteration: &mut ArrayIteration,
        index: usize,
        value: Value,
        mapped: Value,
    ) -> Result<Option<Value>, JsError> {
        match self.iteration_effect(iteration, index, value, mapped) {
            Effect::Store {
                slot,
                value: stored,
            } if !iteration.fresh => {
                if iteration.typed_array {
                    self.typed_array_set(p, iteration.result, slot, stored)?;
                } else {
                    self.create_data_property_or_throw(p, iteration.result, slot, stored)?;
                }
                Ok(None)
            }
            effect => Ok(self.apply_fresh_effect(iteration, effect)),
        }
    }

    /// The effect of a callback's `mapped` result for `value` at `index` of `iteration`'s step
    /// (`staged::array_iteration::apply`), which advances a filter's kept count.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn iteration_effect(
        &self,
        iteration: &mut ArrayIteration,
        index: usize,
        value: Value,
        mapped: Value,
    ) -> Effect {
        step_rules::apply(
            Kind::of(iteration.native),
            index,
            value,
            mapped,
            &mut iteration.kept,
            || self.truthy(mapped),
        )
    }

    /// Applies `effect` to an iteration whose result, if it makes one, ArrayCreate made
    /// (`fresh_array_iteration`): its store and every answer run no guest code and raise
    /// nothing. The answer is the method's value where the step ends it.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn apply_fresh_effect(
        &mut self,
        iteration: &mut ArrayIteration,
        effect: Effect,
    ) -> Option<Value> {
        match effect {
            Effect::Nothing => None,
            Effect::Store { slot, value } if iteration.native == Native::ArrayMap => {
                // `hole_array` made a map's result with every index below the length.
                self.store_fresh_map_element(iteration.result, slot, value);
                None
            }
            Effect::Store { slot, value } => {
                self.store_fresh_array_element(iteration.result, slot, value);
                None
            }
            Effect::Accumulate(value) => {
                iteration.result = value;
                None
            }
            Effect::End(value) => Some(value),
            Effect::EndIndex(index) => Some(Value::number(index as f64)),
        }
    }
}
