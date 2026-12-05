//! iterator protocol: zip combinator.

use super::*;

/// The roots of a zip helper: the helper itself, then its inputs' iterators, their padding and,
/// for a keyed zip, their keys, each in input order.
struct ZipRoots {
    helper: RootId,
    iterators: Vec<RootId>,
    padding: Vec<RootId>,
    keys: Option<Vec<RootId>>,
}

/// The state of one zip step: the mode, whether the zip is done, which inputs are open, the
/// values gathered so far with their roots, and how many inputs have ended.
struct ZipState {
    mode: IteratorZipMode,
    done: bool,
    opened: Vec<bool>,
    values: Vec<Value>,
    value_roots: Vec<RootId>,
    ended_count: usize,
}

impl Vm {
    pub(super) fn iterator_zip(
        &mut self,
        p: &ResidualProgram,
        keyed: bool,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let input = args.first().copied().unwrap_or(Value::UNDEFINED);
        if !self.is_object_like(input) {
            return Err(self.type_error(p, "Iterator.zip requires an object".into()));
        }
        let options = args.get(1).copied().unwrap_or(Value::UNDEFINED);
        let (mode, padding_object) = self.iterator_zip_options(p, options)?;
        let (iterators, keys) = if keyed {
            self.iterator_zip_keyed_inputs(p, input)?
        } else {
            (self.iterator_zip_inputs(p, input)?, None)
        };
        let rooted = iterators
            .iter()
            .chain(keys.iter().flatten())
            .copied()
            .collect::<Vec<_>>();
        self.with_call_roots(rooted, |vm| {
            let padding = vm
                .iterator_zip_padding(p, padding_object, keys.as_deref(), iterators.len())
                .map_err(|error| {
                    let _ = vm.iterator_close_all(p, &iterators, None);
                    error
                })?;
            let padding_values = padding.iter().copied().collect::<Vec<_>>();
            vm.with_call_roots(padding_values, |vm| {
                vm.iterator_zip_helper(p, iterators, padding, mode, keys)
            })
        })
    }

    /// The zip helper over `iterators`, all open, with their `padding` in `mode`.
    fn iterator_zip_helper(
        &mut self,
        p: &ResidualProgram,
        iterators: Vec<Value>,
        padding: Vec<Value>,
        mode: IteratorZipMode,
        keys: Option<Vec<Value>>,
    ) -> Result<Value, JsError> {
        let opened = std::iter::repeat_n(true, iterators.len()).collect::<Vec<_>>();
        self.iterator_helper(
            p,
            Value::UNDEFINED,
            IteratorKind::Zip,
            IteratorHelper::Zip {
                iterators,
                padding,
                mode,
                keys,
                opened,
                done: false,
            },
        )
    }

    pub fn iterator_get_direct(
        &mut self,
        p: &ResidualProgram,
        iterator: Value,
    ) -> Result<Value, JsError> {
        if !self.is_object_like(iterator) {
            return Err(self.type_error(p, "iterator receiver is not an object".into()));
        }
        let next_atom = self.runtime_atoms.next;
        self.with_call_roots([iterator], |vm| {
            let next = vm.get_property(p, iterator, next_atom)?;
            vm.with_call_roots([next], |vm| vm.protocol_iterator(iterator, next))
        })
    }

    pub(super) fn iterator_close_all(
        &mut self,
        p: &ResidualProgram,
        iterators: &[Value],
        final_: Option<Value>,
    ) -> Result<(), JsError> {
        let mut abrupt = None;
        for iterator in iterators.iter().rev().copied().chain(final_) {
            if let Err(error) = self.iterator_close(p, iterator)
                && abrupt.is_none()
            {
                abrupt = Some(error);
            }
        }
        abrupt.map_or(Ok(()), Err)
    }

    pub(super) fn iterator_helper_zip(
        &mut self,
        p: &ResidualProgram,
        helper: Value,
        iterators: Vec<Value>,
        padding: Vec<Value>,
        mode: IteratorZipMode,
        keys: Option<Vec<Value>>,
        opened: Vec<bool>,
        done: bool,
    ) -> Result<Value, JsError> {
        let roots = self.zip_roots(helper, &iterators, &padding, keys.as_deref());
        let state = ZipState {
            mode,
            done,
            opened,
            values: Vec::with_capacity(iterators.len()),
            value_roots: Vec::new(),
            ended_count: 0,
        };
        let result = self.zip_run(p, helper, &roots, state);
        self.zip_release_roots(roots.iterators);
        self.zip_release_roots(roots.padding);
        if let Some(keys) = roots.keys {
            self.zip_release_roots(keys);
        }
        self.heap.release_root(roots.helper);
        result
    }

    /// The roots of a zip helper and of its inputs, padding and keys.
    fn zip_roots(
        &mut self,
        helper: Value,
        iterators: &[Value],
        padding: &[Value],
        keys: Option<&[Value]>,
    ) -> ZipRoots {
        let helper = self.heap.root(helper);
        let iterators = iterators
            .iter()
            .copied()
            .map(|value| self.heap.root(value))
            .collect();
        let padding = padding
            .iter()
            .copied()
            .map(|value| self.heap.root(value))
            .collect();
        let keys = keys.map(|keys| {
            keys.iter()
                .copied()
                .map(|value| self.heap.root(value))
                .collect()
        });
        ZipRoots {
            helper,
            iterators,
            padding,
            keys,
        }
    }

    /// One step of a zip helper: each input in turn, then the end of the step.
    fn zip_run(
        &mut self,
        p: &ResidualProgram,
        helper: Value,
        roots: &ZipRoots,
        mut state: ZipState,
    ) -> Result<Value, JsError> {
        if state.done {
            return self.iterator_result(Value::UNDEFINED, true);
        }
        if roots.iterators.is_empty() {
            let helper = self.zip_helper_value(roots, helper);
            self.mark_iterator_done(helper);
            return self.iterator_result(Value::UNDEFINED, true);
        }
        for index in 0..roots.iterators.len() {
            if self.zip_step_input(p, helper, roots, index, &mut state)? {
                break;
            }
        }
        if state.ended_count == roots.iterators.len() {
            let helper = self.zip_helper_value(roots, helper);
            self.mark_iterator_done(helper);
            let value_roots = std::mem::take(&mut state.value_roots);
            self.zip_release_roots(value_roots);
            return self.iterator_result(Value::UNDEFINED, true);
        }
        if matches!(state.mode, IteratorZipMode::Strict) && state.ended_count > 0 {
            return Err(self.zip_fail_lengths(p, helper, roots, &mut state));
        }
        self.zip_settle(p, helper, roots, state)
    }

    /// The share of input `index` in a zip step: its padding if it is closed, else its next
    /// value. `true` once a shortest zip has an input end, which ends the step.
    fn zip_step_input(
        &mut self,
        p: &ResidualProgram,
        helper: Value,
        roots: &ZipRoots,
        index: usize,
        state: &mut ZipState,
    ) -> Result<bool, JsError> {
        if !state.opened.get(index).copied().unwrap_or(false) {
            let padding_value = self.zip_padding_value(roots, index);
            self.zip_push(state, padding_value);
            return Ok(false);
        }
        let iterator = self
            .heap
            .root_value(roots.iterators[index])
            .unwrap_or(Value::UNDEFINED);
        match self.iterator_helper_step(p, iterator, &[]) {
            Ok(Some(value)) => {
                if matches!(state.mode, IteratorZipMode::Strict) && state.ended_count > 0 {
                    return Err(self.zip_fail_lengths(p, helper, roots, state));
                }
                self.zip_push(state, value);
                Ok(false)
            }
            Ok(None) => self.zip_input_ended(p, helper, roots, index, state),
            Err(error) => Err(self.zip_input_failed(p, helper, roots, index, state, error)),
        }
    }

    /// An input that has ended: its padding is its value now, and a shortest or a strict zip
    /// stops here.
    fn zip_input_ended(
        &mut self,
        p: &ResidualProgram,
        helper: Value,
        roots: &ZipRoots,
        index: usize,
        state: &mut ZipState,
    ) -> Result<bool, JsError> {
        let padding_value = self.zip_padding_value(roots, index);
        self.zip_push(state, padding_value);
        state.opened[index] = false;
        state.ended_count += 1;
        if matches!(state.mode, IteratorZipMode::Shortest) {
            return Ok(true);
        }
        if matches!(state.mode, IteratorZipMode::Strict) && index > 0 && state.ended_count == 1 {
            return Err(self.zip_fail_lengths(p, helper, roots, state));
        }
        Ok(false)
    }

    /// An input whose step failed: it is closed, the zip's other open inputs are closed after
    /// it, and the helper is done. Returns the failure.
    fn zip_input_failed(
        &mut self,
        p: &ResidualProgram,
        helper: Value,
        roots: &ZipRoots,
        index: usize,
        state: &mut ZipState,
        error: JsError,
    ) -> JsError {
        state.opened[index] = false;
        let _ = self.zip_close_open(p, helper, roots, &state.opened);
        let value_roots = std::mem::take(&mut state.value_roots);
        self.zip_release_roots(value_roots);
        error
    }

    /// The end of a zip step with the inputs still open or ended: a finished zip is done with
    /// its values yielded, a shortest or strict zip with an ended input is closed, and any other
    /// yields the step's values.
    fn zip_settle(
        &mut self,
        p: &ResidualProgram,
        helper: Value,
        roots: &ZipRoots,
        state: ZipState,
    ) -> Result<Value, JsError> {
        let iterators = self.zip_collect_roots(&roots.iterators);
        let padding = self.zip_collect_roots(&roots.padding);
        let keys = roots.keys.as_ref().map(|keys| self.zip_collect_roots(keys));
        let helper = self.zip_helper_value(roots, helper);
        if state.opened.iter().all(|is_open| !is_open) {
            return self.zip_finish_done(helper, iterators, padding, keys, state);
        }
        if state.ended_count > 0
            && matches!(
                state.mode,
                IteratorZipMode::Shortest | IteratorZipMode::Strict
            )
        {
            return self.zip_close_ended(p, helper, roots, state);
        }
        self.zip_yield(p, helper, state, iterators, padding, keys)
    }

    /// The end of a zip whose inputs are all closed: the helper is done, its value roots are released, and it
    /// yields undefined.
    fn zip_finish_done(
        &mut self,
        helper: Value,
        iterators: Vec<Value>,
        padding: Vec<Value>,
        keys: Option<Vec<Value>>,
        mut state: ZipState,
    ) -> Result<Value, JsError> {
        self.mark_iterator_done(helper);
        self.update_iterator_helper(
            helper,
            IteratorHelper::Zip {
                iterators,
                padding,
                mode: state.mode,
                keys,
                opened: state.opened,
                done: true,
            },
        );
        let value_roots = std::mem::take(&mut state.value_roots);
        self.zip_release_roots(value_roots);
        self.iterator_result(Value::UNDEFINED, true)
    }

    /// The close of a shortest or strict zip with an ended input: its open inputs are closed,
    /// and a strict zip fails with the lengths error.
    fn zip_close_ended(
        &mut self,
        p: &ResidualProgram,
        helper: Value,
        roots: &ZipRoots,
        mut state: ZipState,
    ) -> Result<Value, JsError> {
        let close_result = self.zip_close_open(p, helper, roots, &state.opened);
        let value_roots = std::mem::take(&mut state.value_roots);
        self.zip_release_roots(value_roots);
        close_result?;
        if matches!(state.mode, IteratorZipMode::Strict) {
            return Err(self.type_error(p, "Iterator.zip iterators have different lengths".into()));
        }
        self.iterator_result(Value::UNDEFINED, true)
    }

    /// The values of a zip step that goes on: they are yielded as an array, or an object keyed
    /// by `keys` for a keyed zip, and the helper keeps its inputs.
    fn zip_yield(
        &mut self,
        p: &ResidualProgram,
        helper: Value,
        state: ZipState,
        iterators: Vec<Value>,
        padding: Vec<Value>,
        keys: Option<Vec<Value>>,
    ) -> Result<Value, JsError> {
        let values = self.zip_collect_roots(&state.value_roots);
        self.update_iterator_helper(
            helper,
            IteratorHelper::Zip {
                iterators,
                padding,
                mode: state.mode,
                keys: keys.clone(),
                opened: state.opened,
                done: false,
            },
        );
        let result = if let Some(keys) = keys {
            let object = self.heap.alloc_object(Self::empty_object(Value::NULL));
            for (key, value) in keys.into_iter().zip(values) {
                self.set_index(p, object, key, value)?;
            }
            object
        } else {
            self.new_array(values)
        };
        self.zip_release_roots(state.value_roots);
        self.iterator_result(result, false)
    }

    /// The error of a strict zip whose inputs differ in length, after closing its open inputs.
    fn zip_fail_lengths(
        &mut self,
        p: &ResidualProgram,
        helper: Value,
        roots: &ZipRoots,
        state: &mut ZipState,
    ) -> JsError {
        let _ = self.zip_close_open(p, helper, roots, &state.opened);
        let value_roots = std::mem::take(&mut state.value_roots);
        self.zip_release_roots(value_roots);
        self.type_error(p, "Iterator.zip iterators have different lengths".into())
    }

    /// Marks the zip helper done and closes its open inputs, reporting the first failure.
    fn zip_close_open(
        &mut self,
        p: &ResidualProgram,
        helper: Value,
        roots: &ZipRoots,
        opened: &[bool],
    ) -> Result<(), JsError> {
        let helper = self.zip_helper_value(roots, helper);
        self.mark_iterator_done(helper);
        let active = self.zip_active(&roots.iterators, opened);
        self.iterator_close_all(p, &active, None)
    }

    /// The zip helper's value: its root's, or `helper` once the root is gone.
    fn zip_helper_value(&self, roots: &ZipRoots, helper: Value) -> Value {
        self.heap.root_value(roots.helper).unwrap_or(helper)
    }

    /// The padding of input `index`, undefined past the padding.
    fn zip_padding_value(&self, roots: &ZipRoots, index: usize) -> Value {
        roots
            .padding
            .get(index)
            .and_then(|root| self.heap.root_value(*root))
            .unwrap_or(Value::UNDEFINED)
    }

    /// The iterators of the inputs still open.
    fn zip_active(&self, iterators: &[RootId], opened: &[bool]) -> Vec<Value> {
        iterators
            .iter()
            .copied()
            .zip(opened.iter().copied())
            .filter_map(|(root, is_open)| is_open.then(|| self.heap.root_value(root)).flatten())
            .collect()
    }

    /// Appends `value` to the step's values, rooting it.
    fn zip_push(&mut self, state: &mut ZipState, value: Value) {
        state.values.push(value);
        state.value_roots.push(self.heap.root(value));
    }
}
