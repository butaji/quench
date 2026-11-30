//! Map and Set builtins: method calls.

use super::*;

impl Vm {
    pub(in crate::vm) fn call_collection_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::MapSizeGetter => match self.heap.map_entries(this) {
                Some(entries) => Ok(Value::number(entries.len() as f64)),
                _ => Err(self.type_error(
                    p,
                    "Map.prototype.size called on incompatible receiver".into(),
                )),
            },
            Native::SetSizeGetter => match self.heap.set_entries(this) {
                Some(entries) => Ok(Value::number(entries.len() as f64)),
                _ => Err(self.type_error(
                    p,
                    "Set.prototype.size called on incompatible receiver".into(),
                )),
            },
            Native::Map => Err(self.type_error(p, "Map constructor requires 'new'".into())),
            Native::Set => Err(self.type_error(p, "Set constructor requires 'new'".into())),
            Native::Iterator => {
                Err(self.type_error(p, "Iterator constructor cannot be called".into()))
            }
            Native::MapGet
            | Native::MapHas
            | Native::SetHas
            | Native::WeakMapGet
            | Native::WeakMapHas
            | Native::WeakSetHas => {
                let key = args.first().copied().unwrap_or(Value::UNDEFINED);
                if self.declined_fast.take() != Some(native)
                    && let Some(found) = self.pure_collection_lookup(native, this, key)
                {
                    return Ok(found);
                }
                let (brand, subject) = match native {
                    Native::MapGet | Native::MapHas => (Brand::Map, "Map method"),
                    Native::SetHas => (Brand::Set, "Set.prototype.has"),
                    Native::WeakMapGet | Native::WeakMapHas => (Brand::WeakMap, "WeakMap method"),
                    _ => (Brand::WeakSet, "WeakSet method"),
                };
                self.require_brand(p, this, brand, subject)?;
                unreachable!("a receiver of the lookup's brand answers it")
            }
            Native::MapSet
            | Native::MapDelete
            | Native::MapClear
            | Native::MapKeys
            | Native::MapValues
            | Native::MapEntries
            | Native::MapForEach => {
                self.require_brand(p, this, Brand::Map, "Map method")?;
                match native {
                    Native::MapSet => {
                        self.map_set(this, args);
                        Ok(this)
                    }
                    Native::MapDelete => {
                        let key = args.first().copied().unwrap_or(Value::UNDEFINED);
                        let Some(index) = self.map_entry_index(this, key) else {
                            return Ok(Value::FALSE);
                        };
                        let Some(entries) = self.heap.map_entries_mut(this) else {
                            unreachable!("receiver validated above")
                        };
                        if let Some(compaction) = entries.remove(index) {
                            self.heap
                                .move_collection_iterators(this, |slot| compaction.new_slot(slot));
                        }
                        Ok(Value::TRUE)
                    }
                    Native::MapClear => {
                        let Some(entries) = self.heap.map_entries_mut(this) else {
                            unreachable!("receiver validated above")
                        };
                        entries.clear();
                        self.heap.move_collection_iterators(this, |_| 0);
                        Ok(Value::UNDEFINED)
                    }
                    Native::MapKeys => self.collection_iterator(this, IteratorKind::MapKeys),
                    Native::MapValues => self.collection_iterator(this, IteratorKind::MapValues),
                    Native::MapEntries => self.collection_iterator(this, IteratorKind::MapEntries),
                    Native::MapForEach => {
                        let callback = args.first().copied().unwrap_or(Value::UNDEFINED);
                        if !self.is_function(callback) {
                            return Err(self.type_error(
                                p,
                                "Map.prototype.forEach callback is not callable".into(),
                            ));
                        }
                        let this_arg = args.get(1).copied().unwrap_or(Value::UNDEFINED);
                        self.with_prepared_callback(callback, this_arg, |vm, prepared| {
                            vm.walk_collection(this, |vm, key, value| {
                                let value = value.unwrap_or(Value::UNDEFINED);
                                vm.call_prepared(p, prepared, &[value, key, this])?;
                                Ok(true)
                            })
                        })?;
                        Ok(Value::UNDEFINED)
                    }
                    _ => unreachable!("Map native dispatch is exhaustive"),
                }
            }
            Native::MapGetOrInsert | Native::MapGetOrInsertComputed => {
                self.require_brand(p, this, Brand::Map, "Map method")?;
                let key = args.first().copied().unwrap_or(Value::UNDEFINED);
                let computed_callback = if native == Native::MapGetOrInsertComputed {
                    let callback = args.get(1).copied().unwrap_or(Value::UNDEFINED);
                    if !self.is_function(callback) {
                        return Err(self.type_error(
                            p,
                            "Map.prototype.getOrInsertComputed callback is not callable".into(),
                        ));
                    }
                    Some(callback)
                } else {
                    None
                };
                let key_hash = self.same_value_zero_hash(key);
                if let Some(index) = self.map_entry_index_hashed(this, key, key_hash)
                    && let Some(entries) = self.heap.map_entries(this) {
                        return Ok(entries.value_at(index));
                    }
                let value = match native {
                    // Nothing ran since the miss above, so the key is still absent and the plain
                    // arm inserts without probing again.
                    Native::MapGetOrInsert => args.get(1).copied().unwrap_or(Value::UNDEFINED),
                    Native::MapGetOrInsertComputed => {
                        let callback = computed_callback.unwrap_or(Value::UNDEFINED);
                        let canonical_key = canonicalize_keyed_collection_key(key);
                        let computed =
                            self.call_value(p, callback, Value::UNDEFINED, &[canonical_key])?;
                        // The callback may have inserted the key: only then is the miss stale.
                        if let Some(index) = self.map_entry_index_hashed(this, key, key_hash) {
                            if let Some(entries) = self.heap.map_entries_mut(this) {
                                entries.set_value(index, computed);
                            }
                            return Ok(computed);
                        }
                        computed
                    }
                    _ => unreachable!("Map get-or-insert dispatch is exhaustive"),
                };
                self.heap.grow_collection_payload(this, |storage| {
                    if let CollectionStorage::Map(entries) = storage {
                        entries.push((key, value), key_hash);
                    }
                });
                Ok(value)
            }
            Native::MapGroupBy => self.group_by(p, args, GroupByKind::Map),
            Native::SetAdd => {
                if !self.set_add(this, args.first().copied().unwrap_or(Value::UNDEFINED)) {
                    return Err(self.type_error(
                        p,
                        "Set.prototype.add called on incompatible receiver".into(),
                    ));
                }
                Ok(this)
            }
            Native::SetDelete => {
                self.require_brand(p, this, Brand::Set, "Set.prototype.delete")?;
                let value = args.first().copied().unwrap_or(Value::UNDEFINED);
                let Some(index) = self.set_entry_index(this, value) else {
                    return Ok(Value::FALSE);
                };
                let Some(entries) = self.heap.set_entries_mut(this) else {
                    return Err(self.type_error(
                        p,
                        "Set.prototype.delete called on incompatible receiver".into(),
                    ));
                };
                if let Some(compaction) = entries.remove(index) {
                    self.heap
                        .move_collection_iterators(this, |slot| compaction.new_slot(slot));
                }
                Ok(Value::TRUE)
            }
            Native::SetClear => {
                self.require_brand(p, this, Brand::Set, "Set.prototype.clear")?;
                let Some(entries) = self.heap.set_entries_mut(this) else {
                    return Err(self.type_error(
                        p,
                        "Set.prototype.clear called on incompatible receiver".into(),
                    ));
                };
                entries.clear();
                self.heap.move_collection_iterators(this, |_| 0);
                Ok(Value::UNDEFINED)
            }
            Native::SetKeys | Native::SetValues => {
                self.require_brand(p, this, Brand::Set, "Set.prototype.values")?;
                self.collection_iterator(this, IteratorKind::SetValues)
            }
            Native::SetEntries => {
                self.require_brand(p, this, Brand::Set, "Set.prototype.entries")?;
                self.collection_iterator(this, IteratorKind::SetEntries)
            }
            Native::SetForEach => {
                let callback = args.first().copied().unwrap_or(Value::UNDEFINED);
                self.require_brand(p, this, Brand::Set, "Set.prototype.forEach")?;
                if !self.is_function(callback) {
                    return Err(self.type_error(p, "callback is not callable".into()));
                }
                let this_arg = args.get(1).copied().unwrap_or(Value::UNDEFINED);
                self.with_prepared_callback(callback, this_arg, |vm, prepared| {
                    vm.walk_collection(this, |vm, value, _| {
                        vm.call_prepared(p, prepared, &[value, value, this])?;
                        Ok(true)
                    })
                })?;
                Ok(Value::UNDEFINED)
            }
            Native::SetDifference
            | Native::SetIntersection
            | Native::SetSymmetricDifference
            | Native::SetUnion
            | Native::SetIsDisjointFrom
            | Native::SetIsSubsetOf
            | Native::SetIsSupersetOf => self.set_relation(p, native, this, args),
            Native::SetSpeciesGetter => Ok(this),
            Native::IteratorNext => self.iterator_next_with_args(p, this, args),
            Native::StringIteratorNext => self.string_iterator_next(p, this, args),
            Native::RegExpStringIteratorNext => self.regexp_string_iterator_next(p, this, args),
            Native::IteratorProtocolNext => self.iterator_next_with_args(p, this, args),
            Native::IteratorProtocolReturn => self.iterator_protocol_return(p, this),
            Native::IteratorFrom => self.iterator_from(p, args),
            Native::IteratorDispose => self.iterator_dispose(p, this),
            Native::IteratorHelperNext => self.iterator_helper_next(p, this, args),
            Native::IteratorHelperReturn => self.iterator_helper_return(p, this),
            Native::IteratorMap
            | Native::IteratorFilter
            | Native::IteratorTake
            | Native::IteratorDrop
            | Native::IteratorFlatMap
            | Native::IteratorReduce
            | Native::IteratorToArray
            | Native::IteratorForEach
            | Native::IteratorEvery
            | Native::IteratorFind
            | Native::IteratorSome => self.iterator_prototype_method(p, native, this, args),
            Native::IteratorConcat | Native::IteratorZip | Native::IteratorZipKeyed => {
                self.iterator_static_method(p, native, args)
            }
            Native::IteratorPrototypeConstructorGetter => self.iterator_prototype_getter(p),
            Native::IteratorPrototypeToStringTagGetter => Ok(self
                .heap
                .alloc_string(JsString::from_str("Iterator"))),
            Native::IteratorPrototypeConstructorSetter => {
                self.iterator_prototype_setter(p, this, "constructor", args)
            }
            Native::IteratorPrototypeToStringTagSetter => {
                self.iterator_prototype_setter(p, this, "Symbol.toStringTag", args)
            }
            Native::ArrayIteratorNext => self.array_iterator_next(p, this, args),
            Native::IteratorClose => self.iterator_close(p, this),
            Native::IteratorSelf => Ok(this),
            Native::AsyncIteratorSelf => Ok(this),
            Native::IteratorReturn => self.generator_return(p, this, args),
            Native::IteratorThrow => self.generator_throw(p, this, args),
            Native::GeneratorNext | Native::GeneratorReturn | Native::GeneratorThrow => {
                self.generator_prototype_method(p, native, this, args)
            }
            Native::AsyncGeneratorNext
            | Native::AsyncGeneratorReturn
            | Native::AsyncGeneratorThrow => self.async_generator_method(p, native, this, args),
            Native::WeakMapSet => {
                self.require_brand(p, this, Brand::WeakMap, "WeakMap method")?;
                let key = self.weak_key(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
                let value = args.get(1).copied().unwrap_or(Value::UNDEFINED);
                let Some(Cell::WeakMap { entries, .. }) = self.heap.get_mut(this) else {
                    return Err(JsError("WeakMap method receiver is not a WeakMap".into()));
                };
                entries.insert((key, value));
                Ok(this)
            }
            Native::WeakMapDelete => {
                self.require_brand(p, this, Brand::WeakMap, "WeakMap method")?;
                // A value that cannot be held weakly was never added: identity alone decides.
                let key = args.first().copied().unwrap_or(Value::UNDEFINED);
                let Some(Cell::WeakMap { entries, .. }) = self.heap.get_mut(this) else {
                    return Err(JsError("WeakMap method receiver is not a WeakMap".into()));
                };
                Ok(Value::boolean(entries.remove(key)))
            }
            Native::WeakMapGetOrInsert => {
                self.require_brand(p, this, Brand::WeakMap, "WeakMap method")?;
                let key = self.weak_key(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
                if let Some(value) = self.heap.get(this).and_then(|cell| match cell {
                    Cell::WeakMap { entries, .. } => entries.get(key),
                    _ => None,
                }) {
                    return Ok(value);
                }
                let value = args.get(1).copied().unwrap_or(Value::UNDEFINED);
                let Some(Cell::WeakMap { entries, .. }) = self.heap.get_mut(this) else {
                    return Err(
                        self.type_error(p, "WeakMap method called on incompatible receiver".into())
                    );
                };
                entries.insert((key, value));
                Ok(value)
            }
            Native::WeakMapGetOrInsertComputed => {
                self.require_brand(p, this, Brand::WeakMap, "WeakMap method")?;
                let key = self.weak_key(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
                let callback = args.get(1).copied().unwrap_or(Value::UNDEFINED);
                if !self.is_function(callback) {
                    return Err(self.type_error(p, "WeakMap callback must be callable".into()));
                }
                if let Some(value) = self.heap.get(this).and_then(|cell| match cell {
                    Cell::WeakMap { entries, .. } => entries.get(key),
                    _ => None,
                }) {
                    return Ok(value);
                }
                let value = self.call_value(p, callback, Value::UNDEFINED, &[key])?;
                let Some(Cell::WeakMap { entries, .. }) = self.heap.get_mut(this) else {
                    return Err(
                        self.type_error(p, "WeakMap method called on incompatible receiver".into())
                    );
                };
                entries.insert((key, value));
                Ok(value)
            }
            Native::WeakSetAdd => {
                self.require_brand(p, this, Brand::WeakSet, "WeakSet method")?;
                let value = self.weak_key(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
                if let Some(Cell::WeakSet { entries, .. }) = self.heap.get_mut(this) {
                    entries.insert(value);
                }
                Ok(this)
            }
            Native::WeakSetDelete => {
                self.require_brand(p, this, Brand::WeakSet, "WeakSet method")?;
                let value = args.first().copied().unwrap_or(Value::UNDEFINED);
                let removed = match self.heap.get_mut(this) {
                    Some(Cell::WeakSet { entries, .. }) => entries.remove(value),
                    _ => false,
                };
                Ok(Value::boolean(removed))
            }
            Native::WeakRefDeref => {
                let Some(Cell::WeakRef { target, .. }) = self.heap.get(this) else {
                    return Err(self.type_error(
                        p,
                        "WeakRef.prototype.deref called on incompatible receiver".into(),
                    ));
                };
                let value = target
                    .and_then(|target| self.heap.weak_value(target))
                    .unwrap_or(Value::UNDEFINED);
                if !value.is_undefined() {
                    self.keep_alive(value);
                }
                Ok(value)
            }
            _ => Err(JsError("invalid collection native".into())),
        }
    }

    /// Visits a Map's or Set's live entries in order, as `forEach` does: entries added during
    /// the walk are visited and entries deleted before their turn are not. `visit` receives
    /// a Map entry's key and value or a Set value and `None`, and returns whether to go on.
    pub(in crate::vm) fn walk_collection(
        &mut self,
        collection: Value,
        mut visit: impl FnMut(&mut Self, Value, Option<Value>) -> Result<bool, JsError>,
    ) -> Result<(), JsError> {
        self.set_collection_walk(collection, true);
        let mut slot = 0;
        let result = loop {
            let next = match self.heap.collection(collection).map(|record| &record.entries) {
                Some(CollectionStorage::Map(entries)) => entries
                    .next_live(slot)
                    .map(|(found, (key, value))| (found, key, Some(value))),
                Some(CollectionStorage::Set(entries)) => entries
                    .next_live(slot)
                    .map(|(found, value)| (found, value, None)),
                None => None,
            };
            let Some((found, key, value)) = next else {
                break Ok(());
            };
            slot = found + 1;
            match visit(self, key, value) {
                Ok(true) => {}
                outcome => break outcome.map(drop),
            }
        };
        self.set_collection_walk(collection, false);
        result
    }

    pub(super) fn set_collection_walk(&mut self, collection: Value, active: bool) {
        match self.heap.collection_storage_mut(collection) {
            Some(CollectionStorage::Map(entries)) if active => entries.begin_walk(),
            Some(CollectionStorage::Map(entries)) => entries.end_walk(),
            Some(CollectionStorage::Set(entries)) if active => entries.begin_walk(),
            Some(CollectionStorage::Set(entries)) => entries.end_walk(),
            None => {}
        }
    }

    /// `Map.prototype.get` or `has` of a Map, or `Set.prototype.has` of a Set: lookups that
    /// read entries only. `None` for any other receiver, whose call raises.
    /// A Map or Set mutator (`set`, `add`, `delete`, `clear`) on a receiver of its own
    /// collection, which runs no guest code: the general step itself
    /// (`call_collection_native`), whose only error is an incompatible receiver, ruled out
    /// here. `None` for any other call.
    pub fn plain_collection_mutation(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        receiver: Value,
        args: &[Value],
    ) -> Option<Value> {
        let owns = match native {
            Native::MapSet | Native::MapDelete | Native::MapClear => self.heap.is_map(receiver),
            Native::SetAdd | Native::SetDelete | Native::SetClear => self.heap.is_set(receiver),
            _ => false,
        };
        owns.then(|| self.call_collection_native(p, native, receiver, args).ok())
            .flatten()
    }
}
