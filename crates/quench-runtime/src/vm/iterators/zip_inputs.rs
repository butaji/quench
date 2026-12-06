//! iterator protocol: zip inputs.

use super::*;

/// The roots one keyed input holds, in order: its iterator, then its key (`Vm::iterator_zip_keyed_inputs`).
const KEYED_INPUT_ROOTS: usize = 2;

/// The mode a `mode` option's string names, if it names one.
fn zip_mode_named(name: &str) -> Option<IteratorZipMode> {
    match name {
        "shortest" => Some(IteratorZipMode::Shortest),
        "longest" => Some(IteratorZipMode::Longest),
        "strict" => Some(IteratorZipMode::Strict),
        _ => None,
    }
}

impl Vm {
    pub(super) fn iterator_zip_options(
        &mut self,
        p: &ResidualProgram,
        options: Value,
    ) -> Result<(IteratorZipMode, Value), JsError> {
        if options.is_undefined() {
            return Ok((IteratorZipMode::Shortest, Value::UNDEFINED));
        }
        if !self.is_object_like(options) {
            return Err(self.type_error(p, "Iterator.zip options must be an object".into()));
        }
        let mode_atom = self.intern_atom("mode");
        let mode_value = self.get_property(p, options, mode_atom)?;
        let mode = match self
            .heap
            .string(mode_value)
            .and_then(|value| zip_mode_named(value.host_string()))
        {
            Some(mode) => mode,
            None if mode_value.is_undefined() => IteratorZipMode::Shortest,
            None => return Err(self.type_error(p, "Iterator.zip mode is invalid".into())),
        };
        let padding = if matches!(mode, IteratorZipMode::Longest) {
            let padding_atom = self.intern_atom("padding");
            self.get_property(p, options, padding_atom)?
        } else {
            Value::UNDEFINED
        };
        if !padding.is_undefined() && !self.is_object_like(padding) {
            return Err(self.type_error(p, "Iterator.zip padding must be an object".into()));
        }
        Ok((mode, padding))
    }

    /// The live values of `roots`, in order, that are still rooted.
    pub(super) fn zip_collect_roots(&self, roots: &[RootId]) -> Vec<Value> {
        roots
            .iter()
            .filter_map(|root| self.core.heap.root_value(*root))
            .collect()
    }

    pub(super) fn zip_release_roots(&mut self, roots: Vec<RootId>) {
        roots.into_iter().for_each(|root| {
            self.core.heap.release_root(root);
        });
    }

    /// The values of `roots` that are still rooted; releases `roots` and `iterator_root`.
    fn zip_finish_roots(&mut self, roots: Vec<RootId>, iterator_root: RootId) -> Vec<Value> {
        let values = self.zip_collect_roots(&roots);
        self.zip_release_roots(roots);
        self.core.heap.release_root(iterator_root);
        values
    }

    /// Roots the iterator of an input in `roots`; a failed input releases `value_root` instead.
    fn zip_add_input(
        &mut self,
        p: &ResidualProgram,
        value: Value,
        value_root: RootId,
        roots: &mut Vec<RootId>,
    ) -> Result<(), JsError> {
        match self
            .iterator_flattenable_source(p, value, IteratorPrimitiveHandling::Reject)
            .and_then(|iterator| self.iterator_get_direct(p, iterator))
        {
            Ok(iterator) => {
                roots.push(self.core.heap.root(iterator));
                self.core.heap.release_root(value_root);
                Ok(())
            }
            Err(error) => {
                self.core.heap.release_root(value_root);
                Err(error)
            }
        }
    }

    /// Closes the iterators of `roots` (after `close_after` when given), releases the roots, and
    /// hands back `error`.
    fn zip_abort(
        &mut self,
        p: &ResidualProgram,
        roots: Vec<RootId>,
        close_after: Option<Value>,
        error: JsError,
    ) -> JsError {
        let iterators = self.zip_collect_roots(&roots);
        let _ = self.iterator_close_all(p, &iterators, close_after);
        self.zip_release_roots(roots);
        error
    }

    pub(super) fn iterator_zip_inputs(
        &mut self,
        p: &ResidualProgram,
        input: Value,
    ) -> Result<Vec<Value>, JsError> {
        let outer = self
            .get_iterator(p, input)
            .and_then(|iterator| self.iterator_get_direct(p, iterator))?;
        let outer_root = self.core.heap.root(outer);
        let mut roots = Vec::new();
        loop {
            let outer = self.core.heap.root_value(outer_root).unwrap_or(outer);
            let next = self.iterator_helper_step(p, outer, &[]);
            let (value, value_root) = match next {
                Ok(Some(value)) => (value, self.core.heap.root(value)),
                Ok(None) => {
                    let iterators = self.zip_collect_roots(&roots);
                    self.zip_release_roots(roots);
                    self.core.heap.release_root(outer_root);
                    return Ok(iterators);
                }
                Err(error) => {
                    let error = self.zip_abort(p, roots, None, error);
                    self.core.heap.release_root(outer_root);
                    return Err(error);
                }
            };
            if let Err(error) = self.zip_add_input(p, value, value_root, &mut roots) {
                let error = self.zip_abort(p, roots, Some(outer), error);
                self.core.heap.release_root(outer_root);
                return Err(error);
            }
        }
    }

    pub(super) fn iterator_zip_keyed_inputs(
        &mut self,
        p: &ResidualProgram,
        input: Value,
    ) -> Result<(Vec<Value>, Option<Vec<Value>>), JsError> {
        let keys_value = self.object_own_keys(p, input)?;
        let keys_root = self.core.heap.root(keys_value);
        let keys = self
            .heap
            .array_elements(keys_value)
            .map_or_else(Vec::new, |elements| elements.to_vec());
        let mut roots = Vec::new();
        let result = self.zip_keyed_collect(p, input, keys, &mut roots);
        let result = match result {
            Ok(result) => Ok(result),
            Err(error) => {
                let iterators = roots
                    .as_chunks::<KEYED_INPUT_ROOTS>()
                    .0
                    .iter()
                    .filter_map(|[iterator, _]| self.core.heap.root_value(*iterator))
                    .collect::<Vec<_>>();
                let _ = self.iterator_close_all(p, &iterators, None);
                Err(error)
            }
        };
        self.zip_release_roots(roots);
        self.core.heap.release_root(keys_root);
        result
    }

    /// Adds an input's iterator root, then its key root, to `roots`; a failed input releases both
    /// roots instead.
    fn zip_keyed_add(
        &mut self,
        p: &ResidualProgram,
        value: Value,
        value_root: RootId,
        property_key_root: RootId,
        roots: &mut Vec<RootId>,
    ) -> Result<(), JsError> {
        match self
            .iterator_flattenable_source(p, value, IteratorPrimitiveHandling::Reject)
            .and_then(|iterator| self.iterator_get_direct(p, iterator))
        {
            Ok(iterator) => {
                roots.push(self.core.heap.root(iterator));
                roots.push(property_key_root);
                self.core.heap.release_root(value_root);
                Ok(())
            }
            Err(error) => {
                self.core.heap.release_root(value_root);
                self.core.heap.release_root(property_key_root);
                Err(error)
            }
        }
    }

    /// The per-key loop of `iterator_zip_keyed_inputs`: every enumerable key whose value is
    /// iterable adds its iterator and key roots, and the results are read from those roots.
    fn zip_keyed_collect(
        &mut self,
        p: &ResidualProgram,
        input: Value,
        keys: Vec<Value>,
        roots: &mut Vec<RootId>,
    ) -> Result<(Vec<Value>, Option<Vec<Value>>), JsError> {
        for key in keys {
            let property_key = self.to_property_key(p, key)?;
            let property_key_root = self.core.heap.root(property_key);
            let atom = self.zip_keyed_atom(p, property_key)?;
            let enumerable = self.zip_keyed_enumerable(p, input, property_key, atom)?;
            if !enumerable {
                self.core.heap.release_root(property_key_root);
                continue;
            }
            let value = match self.zip_keyed_value(p, input, property_key, atom) {
                Ok(value) => value,
                Err(error) => {
                    self.core.heap.release_root(property_key_root);
                    return Err(error);
                }
            };
            if value.is_undefined() {
                self.core.heap.release_root(property_key_root);
                continue;
            }
            let value_root = self.core.heap.root(value);
            self.zip_keyed_add(p, value, value_root, property_key_root, roots)?;
        }
        let (zipped, keyed) = self.zip_keyed_results(roots.as_slice());
        Ok((zipped, Some(keyed)))
    }

    /// The iterators (every first root of a group) and the keys (every second root) still rooted.
    fn zip_keyed_results(&self, roots: &[RootId]) -> (Vec<Value>, Vec<Value>) {
        let iterators = roots
            .iter()
            .filter_map(|root| self.core.heap.root_value(*root))
            .step_by(KEYED_INPUT_ROOTS)
            .collect::<Vec<_>>();
        let output_keys = roots
            .iter()
            .filter_map(|root| self.core.heap.root_value(*root))
            .skip(1)
            .step_by(KEYED_INPUT_ROOTS)
            .collect::<Vec<_>>();
        (iterators, output_keys)
    }

    /// The property name of a keyed input's key, or `None` for a symbol.
    fn zip_keyed_atom(
        &mut self,
        p: &ResidualProgram,
        property_key: Value,
    ) -> Result<Option<Atom>, JsError> {
        if self.core.heap.is_symbol(property_key) {
            return Ok(None);
        }
        let name = self.coerce_js_string(p, property_key)?;
        Ok(Some(self.intern_atom(name.host_string())))
    }

    /// Whether a keyed input's key is an enumerable own property of `input`.
    fn zip_keyed_enumerable(
        &mut self,
        p: &ResidualProgram,
        input: Value,
        property_key: Value,
        atom: Option<Atom>,
    ) -> Result<bool, JsError> {
        if self.core.heap.array(input).is_some()
            || matches!(
                self.core.heap.get(input),
                Some(Cell::Proxy { .. } | Cell::TypedArray { .. })
            )
        {
            let descriptor = self.object_get_own_property_descriptor(p, &[input, property_key])?;
            return Ok(!descriptor.is_undefined()
                && self.descriptor_flag(descriptor, self.atom_state.runtime_atoms.enumerable));
        }
        let key = atom.map_or_else(|| PropertyKey::symbol(property_key), PropertyKey::string);
        Ok(self
            .property_attributes(input, key)
            .unwrap_or(DEFAULT_PROPERTY_ATTRIBUTES)
            .enumerable)
    }

    fn zip_keyed_value(
        &mut self,
        p: &ResidualProgram,
        input: Value,
        property_key: Value,
        atom: Option<Atom>,
    ) -> Result<Value, JsError> {
        match atom {
            Some(atom) => self.get_property(p, input, atom),
            None => self.get_index(p, input, property_key),
        }
    }

    pub(super) fn iterator_zip_padding(
        &mut self,
        p: &ResidualProgram,
        padding: Value,
        keys: Option<&[Value]>,
        count: usize,
    ) -> Result<Vec<Value>, JsError> {
        if padding.is_undefined() {
            return Ok(vec![Value::UNDEFINED; count]);
        }
        if let Some(keys) = keys {
            return self.zip_padding_keyed(p, padding, keys);
        }
        self.zip_padding_values(p, padding, count)
    }

    /// The padding of a keyed zip: each key's property of `padding`, in key order.
    fn zip_padding_keyed(
        &mut self,
        p: &ResidualProgram,
        padding: Value,
        keys: &[Value],
    ) -> Result<Vec<Value>, JsError> {
        let mut values = Vec::with_capacity(keys.len());
        for key in keys.iter().copied() {
            let value = if let Some(name) = self.core.heap.string(key) {
                let name = name.clone();
                let atom = self.intern_js_atom(&name);
                self.get_property(p, padding, atom)?
            } else if self.core.heap.is_symbol(key) {
                self.get_index(p, padding, key)?
            } else {
                return Err(JsError::validation("invalid zipKeyed property key".into()));
            };
            values.push(value);
        }
        Ok(values)
    }

    /// The padding of an unkeyed zip: the first `count` values of `padding`'s iterator, with
    /// undefined for any missing ones.
    fn zip_padding_values(
        &mut self,
        p: &ResidualProgram,
        padding: Value,
        count: usize,
    ) -> Result<Vec<Value>, JsError> {
        let iterator = self
            .get_iterator(p, padding)
            .and_then(|iterator| self.iterator_get_direct(p, iterator))?;
        let iterator_root = self.core.heap.root(iterator);
        let mut values = Vec::with_capacity(count);
        let mut value_roots = Vec::with_capacity(count);
        while values.len() < count {
            let iterator = self.core.heap.root_value(iterator_root).unwrap_or(iterator);
            match self.iterator_helper_step(p, iterator, &[]) {
                Ok(Some(value)) => {
                    values.push(value);
                    value_roots.push(self.core.heap.root(value));
                }
                Ok(None) => {
                    let mut values = self.zip_finish_roots(value_roots, iterator_root);
                    values.resize(count, Value::UNDEFINED);
                    return Ok(values);
                }
                Err(error) => {
                    self.zip_release_roots(value_roots);
                    self.core.heap.release_root(iterator_root);
                    return Err(error);
                }
            };
        }
        let iterator = self.core.heap.root_value(iterator_root).unwrap_or(iterator);
        self.iterator_close(p, iterator)?;
        Ok(self.zip_finish_roots(value_roots, iterator_root))
    }
}
