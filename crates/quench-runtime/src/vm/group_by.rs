use super::collections::canonicalize_keyed_collection_key;
use super::*;

#[derive(Clone, Copy)]
pub enum GroupByKind {
    Object,
    Map,
}

/// The roots a `groupBy` holds while it runs: those it made, released when it returns.
struct GroupByRoots {
    source: RootId,
    callback: RootId,
    iterator: Option<RootId>,
    next: Option<RootId>,
    result: Option<RootId>,
}

/// The rooted iterator of a `groupBy`, its `next` method and its result object.
#[derive(Clone, Copy)]
struct GroupCursor {
    iterator: RootId,
    next: RootId,
    result: RootId,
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
        let mut roots = GroupByRoots {
            source: self.core.heap.root(source),
            callback: self.core.heap.root(callback),
            iterator: None,
            next: None,
            result: None,
        };
        let outcome = self.group_by_rooted(p, kind, &mut roots);
        self.release_group_by_roots(roots);
        outcome
    }

    /// Groups the elements of the iterable rooted in `roots`, recording each root it makes there.
    fn group_by_rooted(
        &mut self,
        p: &ResidualProgram,
        kind: GroupByKind,
        roots: &mut GroupByRoots,
    ) -> Result<Value, JsError> {
        let value = self.core.heap.root_value(roots.source).unwrap();
        let iterator = self.get_iterator(p, value)?;
        let iterator = self.core.heap.root(iterator);
        roots.iterator = Some(iterator);
        let next_atom = self.atom_state.runtime_atoms.next;
        let receiver = self.core.heap.root_value(iterator).unwrap();
        let next = self.get_property(p, receiver, next_atom)?;
        let next = self.core.heap.root(next);
        roots.next = Some(next);
        let result = self.group_result_object(kind);
        let result = self.core.heap.root(result);
        roots.result = Some(result);
        let callee = self.core.heap.root_value(roots.callback).unwrap();
        let cursor = GroupCursor {
            iterator,
            next,
            result,
        };
        self.with_prepared_callback(callee, Value::UNDEFINED, |vm, prepared| {
            vm.group_elements(p, kind, prepared, cursor)
        })
    }

    /// The fresh result of a `groupBy`: a null-prototype object, or a Map of the realm's Map prototype.
    fn group_result_object(&mut self, kind: GroupByKind) -> Value {
        match kind {
            GroupByKind::Object => self.core.heap.alloc_object(Self::empty_object(Value::NULL)),
            GroupByKind::Map => self.core.heap.alloc_map(
                Self::empty_object(
                    self.core
                        .realm
                        .intrinsics
                        .builtin_prototypes
                        .get(&(self.core.realm.globals, Native::Map))
                        .copied()
                        .unwrap_or(self.prototypes.map_proto),
                ),
                Default::default(),
            ),
        }
    }

    /// Adds each element of the iterator at `cursor` to its group, in order, until the iterator is
    /// done; the result object is the value.
    fn group_elements(
        &mut self,
        p: &ResidualProgram,
        kind: GroupByKind,
        prepared: &mut PreparedCallback,
        cursor: GroupCursor,
    ) -> Result<Value, JsError> {
        let mut index = 0u64;
        loop {
            if index >= MAX_SAFE_INTEGER as u64 {
                let error =
                    self.type_error(p, "groupBy iteration exceeds the safe integer limit".into());
                return Err(self.close_group_iteration(p, cursor.iterator, error));
            }
            let Some(value) = self.rooted_iterator_step_value(p, cursor.iterator, cursor.next)?
            else {
                return Ok(self.core.heap.root_value(cursor.result).unwrap());
            };
            let value = self.core.heap.root(value);
            self.group_element(p, cursor, kind, prepared, index, value)?;
            index += 1;
        }
    }

    /// Adds the element rooted at `value`, at `index`, to the group its callback key names. The
    /// element's and the key's roots are released after the entry; an error closes the iteration.
    fn group_element(
        &mut self,
        p: &ResidualProgram,
        cursor: GroupCursor,
        kind: GroupByKind,
        prepared: &mut PreparedCallback,
        index: u64,
        value: RootId,
    ) -> Result<(), JsError> {
        let mut key_root = None;
        let entry = (|| {
            let element = self.core.heap.root_value(value).unwrap();
            let key = self.call_prepared(p, prepared, &[element, Value::number(index as f64)])?;
            let root = self.core.heap.root(key);
            key_root = Some(root);
            let key = match kind {
                GroupByKind::Object => self.to_property_key(p, key)?,
                GroupByKind::Map => canonicalize_keyed_collection_key(key),
            };
            self.core.heap.update_root(root, key);
            let output = self.core.heap.root_value(cursor.result).unwrap();
            let key = self.core.heap.root_value(root).unwrap();
            let element = self.core.heap.root_value(value).unwrap();
            self.add_value_to_group(p, kind, output, key, element)
        })();
        let entry = entry.map_err(|error| self.close_group_iteration(p, cursor.iterator, error));
        for root in [Some(value), key_root].into_iter().flatten() {
            self.core.heap.release_root(root);
        }
        entry
    }

    /// The error of a `groupBy` abrupt at `iterator`: the iterator is closed with `error`.
    fn close_group_iteration(
        &mut self,
        p: &ResidualProgram,
        iterator: RootId,
        error: JsError,
    ) -> JsError {
        let receiver = self.core.heap.root_value(iterator).unwrap();
        self.iterator_abrupt(p, receiver, error)
    }

    fn release_group_by_roots(&mut self, roots: GroupByRoots) {
        for root in [
            Some(roots.source),
            Some(roots.callback),
            roots.iterator,
            roots.next,
            roots.result,
        ]
        .into_iter()
        .flatten()
        {
            self.core.heap.release_root(root);
        }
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
            GroupByKind::Object if !self.core.heap.is_symbol(key) => Some(
                self.string_key_atom(key)
                    .expect("ToPropertyKey returns a string or symbol"),
            ),
            _ => None,
        };
        match self.existing_group(kind, result, key, key_atom) {
            Some(group) => {
                if self
                    .heap
                    .grow_array_elements(group, |elements| elements.push(value))
                    .is_none()
                {
                    unreachable!("groupBy owns array groups")
                }
                Ok(())
            }
            None => self.insert_group(p, kind, result, key, key_atom, value),
        }
    }

    /// The array group of `key` in the `groupBy` result `result`, if it holds one.
    fn existing_group(
        &mut self,
        kind: GroupByKind,
        result: Value,
        key: Value,
        key_atom: Option<Atom>,
    ) -> Option<Value> {
        match kind {
            GroupByKind::Object => match key_atom {
                Some(atom) => self.own_property(result, atom),
                None => self.symbol_property(result, key),
            },
            GroupByKind::Map => self.map_entry_index(result, key).map(|index| {
                let Some(entries) = self.core.heap.map_entries(result) else {
                    unreachable!("groupBy owns a Map result")
                };
                entries.value_at(index)
            }),
        }
    }

    /// Starts the group of `key` in the `groupBy` result `result`, with `value` as its first element.
    fn insert_group(
        &mut self,
        p: &ResidualProgram,
        kind: GroupByKind,
        result: Value,
        key: Value,
        key_atom: Option<Atom>,
        value: Value,
    ) -> Result<(), JsError> {
        let group = self.core.heap.alloc_array(crate::heap::ArrayObject::new(
            Self::empty_object(self.array_prototype_for_realm(self.core.realm.globals)),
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
                let Some(entries) = self.core.heap.map_entries_mut(result) else {
                    unreachable!("groupBy owns a Map result")
                };
                entries.push((key, group), key_hash);
            }
        }
        Ok(())
    }
}
