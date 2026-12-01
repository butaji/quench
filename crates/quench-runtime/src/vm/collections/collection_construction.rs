//! Map and Set builtins: collection construction.

use super::*;

impl Vm {
    pub(in crate::vm) fn is_collection_native(native: Native) -> bool {
        matches!(
            native,
            Native::Map
                | Native::Set
                | Native::Iterator
                | Native::IteratorFrom
                | Native::IteratorDispose
                | Native::IteratorProtocolNext
                | Native::IteratorProtocolReturn
                | Native::IteratorHelperNext
                | Native::IteratorHelperReturn
                | Native::IteratorConcat
                | Native::IteratorZip
                | Native::IteratorZipKeyed
                | Native::IteratorMap
                | Native::IteratorFilter
                | Native::IteratorTake
                | Native::IteratorDrop
                | Native::IteratorFlatMap
                | Native::IteratorReduce
                | Native::IteratorToArray
                | Native::IteratorForEach
                | Native::IteratorEvery
                | Native::IteratorFind
                | Native::IteratorSome
                | Native::IteratorPrototypeConstructorGetter
                | Native::IteratorPrototypeConstructorSetter
                | Native::IteratorPrototypeToStringTagGetter
                | Native::IteratorPrototypeToStringTagSetter
                | Native::MapGet
                | Native::MapSet
                | Native::MapHas
                | Native::MapDelete
                | Native::MapClear
                | Native::MapKeys
                | Native::MapValues
                | Native::MapEntries
                | Native::MapForEach
                | Native::MapGetOrInsert
                | Native::MapGetOrInsertComputed
                | Native::MapGroupBy
                | Native::MapSizeGetter
                | Native::SetAdd
                | Native::SetHas
                | Native::SetDelete
                | Native::SetClear
                | Native::SetKeys
                | Native::SetValues
                | Native::SetEntries
                | Native::SetForEach
                | Native::SetSizeGetter
                | Native::SetDifference
                | Native::SetIntersection
                | Native::SetSymmetricDifference
                | Native::SetUnion
                | Native::SetIsDisjointFrom
                | Native::SetIsSubsetOf
                | Native::SetIsSupersetOf
                | Native::SetSpeciesGetter
                | Native::IteratorNext
                | Native::StringIteratorNext
                | Native::RegExpStringIteratorNext
                | Native::ArrayIteratorNext
                | Native::IteratorClose
                | Native::IteratorSelf
                | Native::AsyncIteratorSelf
                | Native::IteratorReturn
                | Native::IteratorThrow
                | Native::GeneratorNext
                | Native::GeneratorReturn
                | Native::GeneratorThrow
                | Native::AsyncGeneratorNext
                | Native::AsyncGeneratorReturn
                | Native::AsyncGeneratorThrow
                | Native::WeakMapGet
                | Native::WeakMapSet
                | Native::WeakMapHas
                | Native::WeakMapDelete
                | Native::WeakMapGetOrInsert
                | Native::WeakMapGetOrInsertComputed
                | Native::WeakSetAdd
                | Native::WeakSetHas
                | Native::WeakSetDelete
                | Native::WeakRefDeref
        )
    }

    /// AddEntriesFromIterable invokes arbitrary getters, iterators and adders.
    /// Every value retained across those callbacks belongs to a bounded root
    /// scope, including an abrupt completion while IteratorClose runs.
    pub(super) fn initialize_collection_iterable(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        collection: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.with_call_roots([collection], |vm| {
            let Some(iterable) = args
                .first()
                .copied()
                .filter(|value| !value.is_null() && !value.is_undefined())
            else {
                return Ok(collection);
            };
            let (entries, name, error) = match native {
                Native::Map => (
                    CollectionEntries::Pairs,
                    "set",
                    "Map.prototype.set is not callable",
                ),
                Native::WeakMap => (
                    CollectionEntries::Pairs,
                    "set",
                    "WeakMap.prototype.set is not callable",
                ),
                Native::Set => (
                    CollectionEntries::Values,
                    "add",
                    "Set.prototype.add is not callable",
                ),
                Native::WeakSet => (
                    CollectionEntries::Values,
                    "add",
                    "WeakSet.prototype.add is not callable",
                ),
                _ => unreachable!("collection initialization requires a keyed collection"),
            };
            let atom = vm.intern_atom(name);
            let adder = vm.get_property(p, collection, atom)?;
            if !vm.is_function(adder) {
                return Err(vm.type_error(p, error.into()));
            }
            if vm.add_intact_entries(native, collection, adder, iterable) {
                return Ok(collection);
            }
            vm.with_call_roots([adder], |vm| {
                let iterator = vm.get_iterator(p, iterable)?;
                let iterator_root = vm.heap.root(iterator);
                let next = match vm.get_property(p, iterator, vm.runtime_atoms.next) {
                    Ok(next) => vm.heap.root(next),
                    Err(error) => {
                        vm.heap.release_root(iterator_root);
                        return Err(error);
                    }
                };
                let outcome = (|| loop {
                    let Some(entry) = vm.rooted_iterator_step_value(p, iterator_root, next)? else {
                        return Ok(collection);
                    };
                    let result = vm.with_call_roots([entry], |vm| match entries {
                        CollectionEntries::Pairs => {
                            if !vm.is_object_like(entry) {
                                return Err(vm.type_error(
                                    p,
                                    "Iterator value is not an entry object".into(),
                                ));
                            }
                            let key =
                                vm.get_index(p, entry, Value::number(MAP_ENTRY_KEY_INDEX as f64))?;
                            vm.with_call_roots([key], |vm| {
                                let value = vm.get_index(
                                    p,
                                    entry,
                                    Value::number(MAP_ENTRY_VALUE_INDEX as f64),
                                )?;
                                vm.call_value(p, adder, collection, &[key, value])
                            })
                        }
                        CollectionEntries::Values => vm.call_value(p, adder, collection, &[entry]),
                    });
                    if let Err(error) = result {
                        vm.with_call_roots(error.thrown_value(), |vm| {
                            let _ = vm.iterator_close(p, iterator);
                        });
                        return Err(error);
                    }
                })();
                vm.heap.release_root(next);
                vm.heap.release_root(iterator_root);
                outcome
            })
        })
    }

    pub(in crate::vm) fn construct_collection_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        args: &[Value],
        new_target: Value,
    ) -> Result<Value, JsError> {
        let prototype = self.prototype_from_new_target(p, new_target, |vm, p, realm| {
            let (name, intrinsic) = if native == Native::Map {
                ("Map", vm.map_proto)
            } else {
                ("Set", vm.set_proto)
            };
            vm.realm_constructor_prototype(p, realm, name, Some(intrinsic))
        })?;
        let collection = match native {
            Native::Map => self
                .heap
                .alloc_map(Self::empty_object(prototype), Default::default()),
            Native::Set => self
                .heap
                .alloc_set(Self::empty_object(prototype), Default::default()),
            _ => return Err(JsError("invalid collection constructor".into())),
        };
        self.initialize_collection_iterable(p, native, collection, args)
    }
}
