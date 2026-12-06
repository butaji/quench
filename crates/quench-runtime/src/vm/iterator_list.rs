use super::*;

impl Vm {
    // On success the caller owns the value roots; on error this operation releases them.
    pub(super) fn rooted_iterator_list(
        &mut self,
        p: &ResidualProgram,
        source: Value,
        method: Value,
    ) -> Result<Vec<RootId>, JsError> {
        let iterator = self.call_value(p, method, source, &[])?;
        if !self.is_object_like(iterator) {
            return Err(self.type_error(p, "iterator method did not return an object".into()));
        }
        self.rooted_iterator_values(p, iterator)
    }

    pub(super) fn rooted_iterator_values(
        &mut self,
        p: &ResidualProgram,
        iterator: Value,
    ) -> Result<Vec<RootId>, JsError> {
        let iterator_root = self.core.heap.root(iterator);
        let mut next = None;
        let mut values = Vec::new();
        let outcome = (|| {
            let value = self.core.heap.root_value(iterator_root).unwrap();
            let next_atom = self.atom_state.runtime_atoms.next;
            let value = self.get_property(p, value, next_atom)?;
            let next_root = self.core.heap.root(value);
            next = Some(next_root);
            let iterator = self.core.heap.root_value(iterator_root).unwrap();
            if self.steps_as_array_iterator(iterator, value)
                && let Some(rest) = self.take_present_array_values(iterator)
            {
                values.extend(rest.into_iter().map(|value| self.core.heap.root(value)));
                return Ok(());
            }
            loop {
                let outcome = self.rooted_iterator_step_value(p, iterator_root, next_root);
                match outcome? {
                    Some(value) => values.push(self.core.heap.root(value)),
                    None => return Ok(()),
                }
            }
        })();
        for root in [Some(iterator_root), next].into_iter().flatten() {
            self.core.heap.release_root(root);
        }
        self.rooted_values_or_release(values, outcome)
    }

    /// The rooted `values` when the walk `outcome` succeeded, else their roots released and the error.
    fn rooted_values_or_release(
        &mut self,
        values: Vec<RootId>,
        outcome: Result<(), JsError>,
    ) -> Result<Vec<RootId>, JsError> {
        match outcome {
            Ok(()) => Ok(values),
            Err(error) => {
                for value in values {
                    self.core.heap.release_root(value);
                }
                Err(error)
            }
        }
    }

    #[quench_macros::test_visible]
    pub(super) fn rooted_iterator_step_value(
        &mut self,
        p: &ResidualProgram,
        iterator: RootId,
        next: RootId,
    ) -> Result<Option<Value>, JsError> {
        let receiver = self.core.heap.root_value(iterator).unwrap();
        let method = self.core.heap.root_value(next).unwrap();
        // A built-in step that runs no guest code goes straight to its value, with no result
        // object and no reads of its `done` and `value`, as the lane's for-of step makes it.
        match self.iteration_step(receiver, method) {
            super::iterators::IterationStep::Array => {
                if let Some(step) = self.step_present_array_value(receiver) {
                    return Ok(step);
                }
                return self.array_iterator_step(p, receiver);
            }
            super::iterators::IterationStep::Collection => {
                if let Some(step) = self.step_collection(receiver) {
                    return Ok(step);
                }
            }
            _ => {}
        }
        if self.steps_as_array_iterator(receiver, method) {
            return self.array_iterator_step(p, receiver);
        }
        // The intrinsic `next` of the other built-in iterators, stepped without a call frame.
        let step = if self.is_current_realm_native(method, Native::IteratorNext) {
            self.iterator_next(p, receiver)?
        } else {
            self.call_value(p, method, receiver, &[])?
        };
        self.iterator_result_value(p, step)
    }

    pub(super) fn iterator_result_value(
        &mut self,
        p: &ResidualProgram,
        step: Value,
    ) -> Result<Option<Value>, JsError> {
        self.require_iterator_result(p, step)?;
        self.with_call_roots([step], |vm| {
            let done_atom = vm.atom_state.runtime_atoms.done;
            let done = vm.get_property(p, step, done_atom)?;
            if vm.truthy(done) {
                return Ok(None);
            }
            let value_atom = vm.atom_state.runtime_atoms.value;
            vm.get_property(p, step, value_atom).map(Some)
        })
    }

    /// `step`, an iterator's next result, required to be an object.
    pub(super) fn require_iterator_result(
        &mut self,
        p: &ResidualProgram,
        step: Value,
    ) -> Result<(), JsError> {
        if self.is_object_like(step) {
            return Ok(());
        }
        Err(self.type_error(p, "iterator next result is not an object".into()))
    }
}
