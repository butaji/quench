//! promise job queue: aggregate input collection.

use super::*;

impl Vm {
    pub(super) fn aggregate_input(
        &mut self,
        p: &ResidualProgram,
        source: RootId,
        mode: AggregateMode,
    ) -> Result<AggregateInput, JsError> {
        let input = self.core.heap.root_value(source).unwrap();
        if mode.is_keyed() {
            if self.object_data(input).is_none() {
                return Err(self.type_error(p, "Promise keyed input must be an object".into()));
            }
            let array = self.object_own_keys(p, input)?;
            let keys = self
                .heap
                .array_elements(array)
                .map_or_else(Vec::new, |elements| elements.to_vec());
            return Ok(AggregateInput::Keyed {
                keys: keys
                    .into_iter()
                    .map(|key| self.core.heap.root(key))
                    .collect(),
                position: 0,
            });
        }
        let iterator = self.get_iterator(p, input)?;
        let iterator = self.core.heap.root(iterator);
        let next_atom = self.atom_state.runtime_atoms.next;
        let next = self.get_property(p, self.core.heap.root_value(iterator).unwrap(), next_atom);
        match next {
            Ok(next) => Ok(AggregateInput::Iterable {
                iterator,
                next: self.core.heap.root(next),
            }),
            Err(error) => {
                self.core.heap.release_root(iterator);
                Err(error)
            }
        }
    }

    pub(super) fn aggregate_input_step(
        &mut self,
        p: &ResidualProgram,
        source: RootId,
        input: &mut AggregateInput,
    ) -> Result<Option<(Option<Value>, Value)>, JsError> {
        match input {
            AggregateInput::Iterable { iterator, next } => self
                .rooted_iterator_step_value(p, *iterator, *next)
                .map(|value| value.map(|value| (None, value))),
            AggregateInput::Keyed { keys, position } => {
                while let Some(key) = keys.get(*position).copied() {
                    *position += 1;
                    let object = self.core.heap.root_value(source).unwrap();
                    let name = self.core.heap.root_value(key).unwrap();
                    let descriptor = self.object_get_own_property_descriptor(p, &[object, name])?;
                    if descriptor.is_undefined()
                        || !self
                            .descriptor_flag(descriptor, self.atom_state.runtime_atoms.enumerable)
                    {
                        continue;
                    }
                    let object = self.core.heap.root_value(source).unwrap();
                    let name = self.core.heap.root_value(key).unwrap();
                    let value = self.get_index(p, object, name)?;
                    return Ok(Some((Some(self.core.heap.root_value(key).unwrap()), value)));
                }
                Ok(None)
            }
        }
    }

    pub(super) fn reject_aggregate_input_completion(
        &mut self,
        p: &ResidualProgram,
        input: &AggregateInput,
        reject: RootId,
        mut error: JsError,
    ) -> Result<(), JsError> {
        let AggregateInput::Iterable { iterator, .. } = input else {
            return self.reject_aggregate_completion(
                p,
                self.core.heap.root_value(reject).unwrap(),
                error,
            );
        };
        let thrown = error.thrown_value().map(|value| self.core.heap.root(value));
        let iterator = self.core.heap.root_value(*iterator).unwrap();
        let _ = self.iterator_close(p, iterator);
        if let Some(root) = thrown {
            error.replace_thrown_value(self.core.heap.root_value(root).unwrap());
        }
        let reject = self.core.heap.root_value(reject).unwrap();
        let outcome = self.reject_aggregate_completion(p, reject, error);
        if let Some(root) = thrown {
            self.core.heap.release_root(root);
        }
        outcome
    }

    pub(super) fn reject_aggregate_completion(
        &mut self,
        p: &ResidualProgram,
        reject: Value,
        error: JsError,
    ) -> Result<(), JsError> {
        let reason = error
            .thrown_value()
            .unwrap_or_else(|| self.core.heap.alloc(Cell::Error(error.into_message())));
        self.call_value(p, reject, Value::UNDEFINED, &[reason])?;
        Ok(())
    }
}
