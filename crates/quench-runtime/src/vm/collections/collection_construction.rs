//! Map and Set builtins: collection construction.

use super::*;

/// A keyed collection constructor: the Map, Set, WeakMap or WeakSet it builds.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum KeyedCtor {
    Map,
    Set,
    WeakMap,
    WeakSet,
}

impl KeyedCtor {
    pub(super) fn native(self) -> Native {
        match self {
            Self::Map => Native::Map,
            Self::Set => Native::Set,
            Self::WeakMap => Native::WeakMap,
            Self::WeakSet => Native::WeakSet,
        }
    }

    /// The entry shape, adder method name and not-callable message of this constructor.
    fn adder(self) -> (CollectionEntries, &'static str, &'static str) {
        match self {
            Self::Map => (
                CollectionEntries::Pairs,
                "set",
                "Map.prototype.set is not callable",
            ),
            Self::WeakMap => (
                CollectionEntries::Pairs,
                "set",
                "WeakMap.prototype.set is not callable",
            ),
            Self::Set => (
                CollectionEntries::Values,
                "add",
                "Set.prototype.add is not callable",
            ),
            Self::WeakSet => (
                CollectionEntries::Values,
                "add",
                "WeakSet.prototype.add is not callable",
            ),
        }
    }
}

impl Vm {
    pub(in crate::vm) fn is_collection_native(native: Native) -> bool {
        Self::is_keyed_collection_native(native)
            || Self::is_iterator_protocol_native(native)
            || Self::is_iterator_step_native(native)
            || Self::is_weak_collection_native(native)
    }

    /// The Map and Set constructors and their methods, accessors and iterators.
    fn is_keyed_collection_native(native: Native) -> bool {
        matches!(
            native,
            Native::Map
                | Native::Set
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
        )
    }

    /// The Iterator constructor, its helpers and the Iterator prototype's accessors.
    fn is_iterator_protocol_native(native: Native) -> bool {
        matches!(
            native,
            Native::Iterator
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
        )
    }

    /// The `next`, `return` and `throw` natives of iterators and generators.
    fn is_iterator_step_native(native: Native) -> bool {
        matches!(
            native,
            Native::IteratorNext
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
        )
    }

    /// The WeakMap, WeakSet and WeakRef natives.
    fn is_weak_collection_native(native: Native) -> bool {
        matches!(
            native,
            Native::WeakMapGet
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
        ctor: KeyedCtor,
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
            let (entries, name, error) = ctor.adder();
            let atom = vm.intern_atom(name);
            let adder = vm.get_property(p, collection, atom)?;
            if !vm.is_function(adder) {
                return Err(vm.type_error(p, error.into()));
            }
            if vm.add_intact_entries(ctor.native(), collection, adder, iterable) {
                return Ok(collection);
            }
            vm.with_call_roots([adder], |vm| {
                vm.add_iterable_entries(p, collection, adder, entries, iterable)
            })
        })
    }

    /// Adds every entry of `iterable` to `collection` through `adder`; an adder that throws
    /// closes the iterator.
    fn add_iterable_entries(
        &mut self,
        p: &ResidualProgram,
        collection: Value,
        adder: Value,
        entries: CollectionEntries,
        iterable: Value,
    ) -> Result<Value, JsError> {
        let iterator = self.get_iterator(p, iterable)?;
        let iterator_root = self.heap.root(iterator);
        let next = match self.get_property(p, iterator, self.atom.runtime.next) {
            Ok(next) => self.heap.root(next),
            Err(error) => {
                self.heap.release_root(iterator_root);
                return Err(error);
            }
        };
        let outcome = (|| loop {
            let Some(entry) = self.rooted_iterator_step_value(p, iterator_root, next)? else {
                return Ok(collection);
            };
            let result = self.with_call_roots([entry], |vm| {
                vm.add_entry(p, collection, adder, entries, entry)
            });
            if let Err(error) = result {
                self.with_call_roots(error.thrown_value(), |vm| {
                    let _ = vm.iterator_close(p, iterator);
                });
                return Err(error);
            }
        })();
        self.heap.release_root(next);
        self.heap.release_root(iterator_root);
        outcome
    }

    /// Adds one iterated value through `adder`: a bare value, or a `[key, value]` entry pair.
    fn add_entry(
        &mut self,
        p: &ResidualProgram,
        collection: Value,
        adder: Value,
        entries: CollectionEntries,
        entry: Value,
    ) -> Result<Value, JsError> {
        match entries {
            CollectionEntries::Pairs => self.add_pair_entry(p, collection, adder, entry),
            CollectionEntries::Values => self.call_value(p, adder, collection, &[entry]),
        }
    }

    /// Adds the entry object `entry`, reading its key and value at the entry indices.
    fn add_pair_entry(
        &mut self,
        p: &ResidualProgram,
        collection: Value,
        adder: Value,
        entry: Value,
    ) -> Result<Value, JsError> {
        if !self.is_object_like(entry) {
            return Err(self.type_error(p, "Iterator value is not an entry object".into()));
        }
        let key = self.get_index(p, entry, Value::number(MAP_ENTRY_KEY_INDEX as f64))?;
        self.with_call_roots([key], |vm| {
            let value = vm.get_index(p, entry, Value::number(MAP_ENTRY_VALUE_INDEX as f64))?;
            vm.call_value(p, adder, collection, &[key, value])
        })
    }

    pub(in crate::vm) fn construct_collection_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        args: &[Value],
        new_target: Value,
    ) -> Result<Value, JsError> {
        let ctor = match native {
            Native::Map => KeyedCtor::Map,
            Native::Set => KeyedCtor::Set,
            _ => return Err(JsError("invalid collection constructor".into())),
        };
        let prototype = self.prototype_from_new_target(p, new_target, |vm, p, realm| {
            let (name, intrinsic) = if ctor == KeyedCtor::Map {
                ("Map", vm.proto.map)
            } else {
                ("Set", vm.proto.set)
            };
            vm.realm_constructor_prototype(p, realm, name, Some(intrinsic))
        })?;
        let collection = match ctor {
            KeyedCtor::Map => self
                .heap
                .alloc_map(Self::empty_object(prototype), Default::default()),
            KeyedCtor::Set => self
                .heap
                .alloc_set(Self::empty_object(prototype), Default::default()),
            KeyedCtor::WeakMap | KeyedCtor::WeakSet => {
                return Err(JsError("invalid collection constructor".into()));
            }
        };
        self.initialize_collection_iterable(p, ctor, collection, args)
    }
}
