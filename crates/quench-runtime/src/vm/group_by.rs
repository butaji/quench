use super::collections::canonicalize_keyed_collection_key;
use super::*;

#[derive(Clone, Copy)]
pub enum GroupByKind {
    Object,
    Map,
}

impl Vm {
    #[quench_macros::test_visible]
    pub(super) fn group_by(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
        kind: GroupByKind,
    ) -> Result<Value, JsError> {
        let source = args.first().copied().unwrap_or(Value::UNDEFINED);
        let callback = args.get(1).copied().unwrap_or(Value::UNDEFINED);
        self.require_object_coercible(p, source)?;
        if !self.is_function(callback) {
            return Err(self.type_error(p, "groupBy callback is not callable".into()));
        }
        let source = self.heap.root(source);
        let callback = self.heap.root(callback);
        let mut iterator_root = None;
        let mut next_root = None;
        let mut result_root = None;
        let outcome = (|| {
            let value = self.heap.root_value(source).unwrap();
            let iterator = self.get_iterator(p, value)?;
            let iterator = self.heap.root(iterator);
            iterator_root = Some(iterator);
            let next_atom = self.runtime_atoms.next;
            let receiver = self.heap.root_value(iterator).unwrap();
            let next = self.get_property(p, receiver, next_atom)?;
            let next = self.heap.root(next);
            next_root = Some(next);
            let result = match kind {
                GroupByKind::Object => self.heap.alloc_object(Self::empty_object(Value::NULL)),
                GroupByKind::Map => self.heap.alloc_map(
                    Self::empty_object(
                        self.realm
                            .intrinsics
                            .builtin_prototypes
                            .get(&(self.realm.globals, Native::Map))
                            .copied()
                            .unwrap_or(self.map_proto),
                    ),
                    Default::default(),
                ),
            };
            let result = self.heap.root(result);
            result_root = Some(result);
            let callee = self.heap.root_value(callback).unwrap();
            self.with_prepared_callback(
                callee,
                Value::UNDEFINED,
                |vm, prepared| -> Result<Value, JsError> {
                    let mut index = 0u64;
                    loop {
                        if index >= MAX_SAFE_INTEGER as u64 {
                            let error = vm.type_error(
                                p,
                                "groupBy iteration exceeds the safe integer limit".into(),
                            );
                            let receiver = vm.heap.root_value(iterator).unwrap();
                            return Err(vm.iterator_abrupt(p, receiver, error));
                        }
                        let Some(value) = vm.rooted_iterator_step_value(p, iterator, next)? else {
                            return Ok(vm.heap.root_value(result).unwrap());
                        };
                        let value = vm.heap.root(value);
                        let mut key_root = None;
                        let entry = (|| {
                            let element = vm.heap.root_value(value).unwrap();
                            let key = vm.call_prepared(
                                p,
                                prepared,
                                &[element, Value::number(index as f64)],
                            )?;
                            let root = vm.heap.root(key);
                            key_root = Some(root);
                            let key = match kind {
                                GroupByKind::Object => vm.to_property_key(p, key)?,
                                GroupByKind::Map => canonicalize_keyed_collection_key(key),
                            };
                            vm.heap.update_root(root, key);
                            let output = vm.heap.root_value(result).unwrap();
                            let key = vm.heap.root_value(root).unwrap();
                            let element = vm.heap.root_value(value).unwrap();
                            vm.add_value_to_group(p, kind, output, key, element)
                        })();
                        let entry = entry.map_err(|error| {
                            let receiver = vm.heap.root_value(iterator).unwrap();
                            vm.iterator_abrupt(p, receiver, error)
                        });
                        for root in [Some(value), key_root].into_iter().flatten() {
                            vm.heap.release_root(root);
                        }
                        entry?;
                        index += 1;
                    }
                },
            )
        })();
        for root in [
            Some(source),
            Some(callback),
            iterator_root,
            next_root,
            result_root,
        ]
        .into_iter()
        .flatten()
        {
            self.heap.release_root(root);
        }
        outcome
    }

    fn add_value_to_group(
        &mut self,
        p: &ResidualProgram,
        kind: GroupByKind,
        result: Value,
        key: Value,
        value: Value,
    ) -> Result<(), JsError> {
        // An Object result's string key, interned once for both the lookup and the new group.
        let key_atom = match kind {
            GroupByKind::Object if !self.heap.is_symbol(key) => Some(
                self.string_key_atom(key)
                    .expect("ToPropertyKey returns a string or symbol"),
            ),
            _ => None,
        };
        let group = match kind {
            GroupByKind::Object => match key_atom {
                Some(atom) => self.own_property(result, atom),
                None => self.symbol_property(result, key),
            },
            GroupByKind::Map => self.map_entry_index(result, key).map(|index| {
                let Some(entries) = self.heap.map_entries(result) else {
                    unreachable!("groupBy owns a Map result")
                };
                entries.value_at(index)
            }),
        };
        if let Some(group) = group {
            if self
                .heap
                .grow_array_elements(group, |elements| elements.push(value))
                .is_none()
            {
                unreachable!("groupBy owns array groups")
            }
        } else {
            let group = self.heap.alloc_array(crate::heap::ArrayObject::new(
                Self::empty_object(self.array_prototype_for_realm(self.realm.globals)),
                vec![value],
            ));
            match kind {
                GroupByKind::Object => match key_atom {
                    Some(atom) => {
                        self.set_property(result, atom, group)?;
                    }
                    None => {
                        self.set_index(p, result, key, group)?;
                    }
                },
                GroupByKind::Map => {
                    let key_hash = self.same_value_zero_hash(key);
                    let Some(entries) = self.heap.map_entries_mut(result) else {
                        unreachable!("groupBy owns a Map result")
                    };
                    entries.push((key, group), key_hash);
                }
            }
        }
        Ok(())
    }
}
