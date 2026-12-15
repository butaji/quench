//! Map and Set builtins: method calls.

use super::*;
use crate::vm::native_family::native_family;

mod iterator_natives;
mod set_natives;
mod weak_natives;

native_family! {
    /// The collection constructors, the size getters and `Map.groupBy`.
    pub(in crate::vm) StaticNative {
        MapSizeGetter => MapSizeGetter,
        SetSizeGetter => SetSizeGetter,
        Map => Map,
        Set => Set,
        Iterator => Iterator,
        MapGroupBy => MapGroupBy,
    }
}

native_family! {
    /// The reads that answer from the entries: `get` and `has` of a Map, `has` of a Set and of a
    /// WeakMap or WeakSet.
    pub(in crate::vm) LookupNative {
        MapGet => MapGet,
        MapHas => MapHas,
        SetHas => SetHas,
        WeakMapGet => WeakMapGet,
        WeakMapHas => WeakMapHas,
        WeakSetHas => WeakSetHas,
    }
}

impl LookupNative {
    /// The `Native` this member is.
    pub fn native(self) -> crate::library_surface::Native {
        match self {
            Self::MapGet => crate::library_surface::Native::MapGet,
            Self::MapHas => crate::library_surface::Native::MapHas,
            Self::SetHas => crate::library_surface::Native::SetHas,
            Self::WeakMapGet => crate::library_surface::Native::WeakMapGet,
            Self::WeakMapHas => crate::library_surface::Native::WeakMapHas,
            Self::WeakSetHas => crate::library_surface::Native::WeakSetHas,
        }
    }
}

native_family! {
    /// The Map natives that write or walk the entries, and the get-or-insert methods.
    pub(in crate::vm) MapNative {
        Set => MapSet,
        Delete => MapDelete,
        Clear => MapClear,
        Keys => MapKeys,
        Values => MapValues,
        Entries => MapEntries,
        ForEach => MapForEach,
        GetOrInsert => MapGetOrInsert,
        GetOrInsertComputed => MapGetOrInsertComputed,
    }
}

native_family! {
    /// The Set natives other than the lookup.
    pub(in crate::vm) SetNative {
        Add => SetAdd,
        Delete => SetDelete,
        Clear => SetClear,
        Keys => SetKeys,
        Values => SetValues,
        Entries => SetEntries,
        ForEach => SetForEach,
        Difference => SetDifference,
        Intersection => SetIntersection,
        SymmetricDifference => SetSymmetricDifference,
        Union => SetUnion,
        IsDisjointFrom => SetIsDisjointFrom,
        IsSubsetOf => SetIsSubsetOf,
        IsSupersetOf => SetIsSupersetOf,
        SpeciesGetter => SetSpeciesGetter,
    }
}

native_family! {
    /// The WeakMap, WeakSet and WeakRef natives other than the lookups.
    pub(in crate::vm) WeakNative {
        WeakMapSet => WeakMapSet,
        WeakMapDelete => WeakMapDelete,
        WeakMapGetOrInsert => WeakMapGetOrInsert,
        WeakMapGetOrInsertComputed => WeakMapGetOrInsertComputed,
        WeakSetAdd => WeakSetAdd,
        WeakSetDelete => WeakSetDelete,
        WeakRefDeref => WeakRefDeref,
    }
}

native_family! {
    /// The iterator, iterator-helper, Iterator-prototype, generator and async generator natives.
    pub(in crate::vm) IteratorNative {
        IteratorNext => IteratorNext,
        StringIteratorNext => StringIteratorNext,
        RegExpStringIteratorNext => RegExpStringIteratorNext,
        IteratorProtocolNext => IteratorProtocolNext,
        IteratorProtocolReturn => IteratorProtocolReturn,
        IteratorFrom => IteratorFrom,
        IteratorDispose => IteratorDispose,
        IteratorHelperNext => IteratorHelperNext,
        IteratorHelperReturn => IteratorHelperReturn,
        IteratorMap => IteratorMap,
        IteratorFilter => IteratorFilter,
        IteratorTake => IteratorTake,
        IteratorDrop => IteratorDrop,
        IteratorFlatMap => IteratorFlatMap,
        IteratorReduce => IteratorReduce,
        IteratorToArray => IteratorToArray,
        IteratorForEach => IteratorForEach,
        IteratorEvery => IteratorEvery,
        IteratorFind => IteratorFind,
        IteratorSome => IteratorSome,
        IteratorConcat => IteratorConcat,
        IteratorZip => IteratorZip,
        IteratorZipKeyed => IteratorZipKeyed,
        IteratorPrototypeConstructorGetter => IteratorPrototypeConstructorGetter,
        IteratorPrototypeToStringTagGetter => IteratorPrototypeToStringTagGetter,
        IteratorPrototypeConstructorSetter => IteratorPrototypeConstructorSetter,
        IteratorPrototypeToStringTagSetter => IteratorPrototypeToStringTagSetter,
        ArrayIteratorNext => ArrayIteratorNext,
        IteratorClose => IteratorClose,
        IteratorSelf => IteratorSelf,
        AsyncIteratorSelf => AsyncIteratorSelf,
        IteratorReturn => IteratorReturn,
        IteratorThrow => IteratorThrow,
        GeneratorNext => GeneratorNext,
        GeneratorReturn => GeneratorReturn,
        GeneratorThrow => GeneratorThrow,
        AsyncGeneratorNext => AsyncGeneratorNext,
        AsyncGeneratorReturn => AsyncGeneratorReturn,
        AsyncGeneratorThrow => AsyncGeneratorThrow,
    }
}

impl IteratorNative {
    /// The `Native` this member is.
    pub fn native(self) -> crate::library_surface::Native {
        match self {
            Self::IteratorNext => crate::library_surface::Native::IteratorNext,
            Self::StringIteratorNext => crate::library_surface::Native::StringIteratorNext,
            Self::RegExpStringIteratorNext => crate::library_surface::Native::RegExpStringIteratorNext,
            Self::IteratorProtocolNext => crate::library_surface::Native::IteratorProtocolNext,
            Self::IteratorProtocolReturn => crate::library_surface::Native::IteratorProtocolReturn,
            Self::IteratorFrom => crate::library_surface::Native::IteratorFrom,
            Self::IteratorDispose => crate::library_surface::Native::IteratorDispose,
            Self::IteratorHelperNext => crate::library_surface::Native::IteratorHelperNext,
            Self::IteratorHelperReturn => crate::library_surface::Native::IteratorHelperReturn,
            Self::IteratorMap => crate::library_surface::Native::IteratorMap,
            Self::IteratorFilter => crate::library_surface::Native::IteratorFilter,
            Self::IteratorTake => crate::library_surface::Native::IteratorTake,
            Self::IteratorDrop => crate::library_surface::Native::IteratorDrop,
            Self::IteratorFlatMap => crate::library_surface::Native::IteratorFlatMap,
            Self::IteratorReduce => crate::library_surface::Native::IteratorReduce,
            Self::IteratorToArray => crate::library_surface::Native::IteratorToArray,
            Self::IteratorForEach => crate::library_surface::Native::IteratorForEach,
            Self::IteratorEvery => crate::library_surface::Native::IteratorEvery,
            Self::IteratorFind => crate::library_surface::Native::IteratorFind,
            Self::IteratorSome => crate::library_surface::Native::IteratorSome,
            Self::IteratorConcat => crate::library_surface::Native::IteratorConcat,
            Self::IteratorZip => crate::library_surface::Native::IteratorZip,
            Self::IteratorZipKeyed => crate::library_surface::Native::IteratorZipKeyed,
            Self::IteratorPrototypeConstructorGetter => crate::library_surface::Native::IteratorPrototypeConstructorGetter,
            Self::IteratorPrototypeToStringTagGetter => crate::library_surface::Native::IteratorPrototypeToStringTagGetter,
            Self::IteratorPrototypeConstructorSetter => crate::library_surface::Native::IteratorPrototypeConstructorSetter,
            Self::IteratorPrototypeToStringTagSetter => crate::library_surface::Native::IteratorPrototypeToStringTagSetter,
            Self::ArrayIteratorNext => crate::library_surface::Native::ArrayIteratorNext,
            Self::IteratorClose => crate::library_surface::Native::IteratorClose,
            Self::IteratorSelf => crate::library_surface::Native::IteratorSelf,
            Self::AsyncIteratorSelf => crate::library_surface::Native::AsyncIteratorSelf,
            Self::IteratorReturn => crate::library_surface::Native::IteratorReturn,
            Self::IteratorThrow => crate::library_surface::Native::IteratorThrow,
            Self::GeneratorNext => crate::library_surface::Native::GeneratorNext,
            Self::GeneratorReturn => crate::library_surface::Native::GeneratorReturn,
            Self::GeneratorThrow => crate::library_surface::Native::GeneratorThrow,
            Self::AsyncGeneratorNext => crate::library_surface::Native::AsyncGeneratorNext,
            Self::AsyncGeneratorReturn => crate::library_surface::Native::AsyncGeneratorReturn,
            Self::AsyncGeneratorThrow => crate::library_surface::Native::AsyncGeneratorThrow,
        }
    }
}

/// A collection native, sorted once at the dispatch edge into the family that runs it.
#[derive(Clone, Copy)]
enum CollectionCall {
    Static(StaticNative),
    Lookup(LookupNative),
    Map(MapNative),
    Set(SetNative),
    Weak(WeakNative),
    Iterator(IteratorNative),
}

impl CollectionCall {
    fn of(native: Native) -> Option<Self> {
        StaticNative::of(native)
            .map(Self::Static)
            .or_else(|| LookupNative::of(native).map(Self::Lookup))
            .or_else(|| MapNative::of(native).map(Self::Map))
            .or_else(|| SetNative::of(native).map(Self::Set))
            .or_else(|| WeakNative::of(native).map(Self::Weak))
            .or_else(|| IteratorNative::of(native).map(Self::Iterator))
    }
}

impl LookupNative {
    /// The brand a receiver must hold for this lookup, and the subject its error names.
    fn brand(self) -> (Brand, &'static str) {
        match self {
            Self::MapGet | Self::MapHas => (Brand::Map, "Map method"),
            Self::SetHas => (Brand::Set, "Set.prototype.has"),
            Self::WeakMapGet | Self::WeakMapHas => (Brand::WeakMap, "WeakMap method"),
            Self::WeakSetHas => (Brand::WeakSet, "WeakSet method"),
        }
    }
}

impl Vm {
    #[quench_macros::test_visible]
    pub(in crate::vm) fn call_collection_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match CollectionCall::of(native) {
            Some(CollectionCall::Static(native)) => {
                self.collection_constructors_and_statics(p, native, this, args)
            }
            Some(CollectionCall::Lookup(native)) => self.collection_lookup(p, native, this, args),
            Some(CollectionCall::Map(native)) => self.collection_map_native(p, native, this, args),
            Some(CollectionCall::Set(native)) => self.collection_set_native(p, native, this, args),
            Some(CollectionCall::Weak(native)) => {
                self.collection_weak_native(p, native, this, args)
            }
            Some(CollectionCall::Iterator(native)) => {
                self.collection_iterator_native(p, native, this, args)
            }
            None => Err(JsError("invalid collection native".into())),
        }
    }

    fn collection_constructors_and_statics(
        &mut self,
        p: &ResidualProgram,
        native: StaticNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            StaticNative::MapSizeGetter => match self.heap.map_entries(this) {
                Some(entries) => Ok(Value::number(entries.len() as f64)),
                None => Err(self.type_error(
                    p,
                    "Map.prototype.size called on incompatible receiver".into(),
                )),
            },
            StaticNative::SetSizeGetter => match self.heap.set_entries(this) {
                Some(entries) => Ok(Value::number(entries.len() as f64)),
                None => Err(self.type_error(
                    p,
                    "Set.prototype.size called on incompatible receiver".into(),
                )),
            },
            StaticNative::Map => Err(self.type_error(p, "Map constructor requires 'new'".into())),
            StaticNative::Set => Err(self.type_error(p, "Set constructor requires 'new'".into())),
            StaticNative::Iterator => {
                Err(self.type_error(p, "Iterator constructor cannot be called".into()))
            }
            StaticNative::MapGroupBy => self.group_by(p, args, GroupByKind::Map),
        }
    }

    /// `get` and `has` of a Map, a Set or a weak collection: answered from the entries, after
    /// the brand check when the fast path did not answer.
    fn collection_lookup(
        &mut self,
        p: &ResidualProgram,
        native: LookupNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let key = args.first().copied().unwrap_or(Value::UNDEFINED);
        if self.call.declined_fast.take() != Some(native.native())
            && let Some(found) = self.pure_lookup_member(native, this, key)
        {
            return Ok(found);
        }
        let (brand, subject) = native.brand();
        self.require_brand(p, this, brand, subject)?;
        self.pure_lookup_member(native, this, key)
            .ok_or_else(|| self.incompatible_receiver(p, subject))
    }

    fn collection_map_native(
        &mut self,
        p: &ResidualProgram,
        native: MapNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            MapNative::Set => {
                self.require_brand(p, this, Brand::Map, "Map method")?;
                self.map_set(this, args);
                Ok(this)
            }
            MapNative::Delete => self.map_delete(p, this, args),
            MapNative::Clear => self.map_clear(p, this),
            MapNative::Keys => self.map_iterator(p, this, IteratorKind::MapKeys),
            MapNative::Values => self.map_iterator(p, this, IteratorKind::MapValues),
            MapNative::Entries => self.map_iterator(p, this, IteratorKind::MapEntries),
            MapNative::ForEach => self.map_for_each(p, this, args),
            MapNative::GetOrInsert => self.map_get_or_insert(p, this, args),
            MapNative::GetOrInsertComputed => self.map_get_or_insert_computed(p, this, args),
        }
    }

    fn map_delete(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.require_brand(p, this, Brand::Map, "Map method")?;
        let key = args.first().copied().unwrap_or(Value::UNDEFINED);
        let Some(index) = self.map_entry_index(this, key) else {
            return Ok(Value::FALSE);
        };
        let removed = self
            .heap
            .with_map_entries_mut(this, |entries| entries.remove(index));
        let Some(removed) = removed else {
            return Err(self.incompatible_receiver(p, "Map method"));
        };
        if let Some(compaction) = removed {
            self.heap
                .move_collection_iterators(this, |slot| compaction.new_slot(slot));
        }
        Ok(Value::TRUE)
    }

    fn map_clear(&mut self, p: &ResidualProgram, this: Value) -> Result<Value, JsError> {
        self.require_brand(p, this, Brand::Map, "Map method")?;
        self.heap
            .with_map_entries_mut(this, |entries| entries.clear())
            .ok_or_else(|| self.incompatible_receiver(p, "Map method"))?;
        self.heap.move_collection_iterators(this, |_| 0);
        Ok(Value::UNDEFINED)
    }

    /// The iterator of a Map's keys, values or entries, after the brand check.
    fn map_iterator(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        kind: IteratorKind,
    ) -> Result<Value, JsError> {
        self.require_brand(p, this, Brand::Map, "Map method")?;
        self.collection_iterator(this, kind)
    }

    fn map_for_each(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.require_brand(p, this, Brand::Map, "Map method")?;
        let callback = args.first().copied().unwrap_or(Value::UNDEFINED);
        if !self.is_function(callback) {
            return Err(self.type_error(p, "Map.prototype.forEach callback is not callable".into()));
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

    /// `Map.prototype.getOrInsert`: the value of `key`, inserting `args[1]` when it is absent.
    fn map_get_or_insert(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.require_brand(p, this, Brand::Map, "Map method")?;
        let key = args.first().copied().unwrap_or(Value::UNDEFINED);
        let key_hash = self.same_value_zero_hash(key);
        if let Some(found) = self.map_value_of(this, key, key_hash) {
            return Ok(found);
        }
        // Nothing ran since the miss above, so the key is still absent and this inserts
        // without probing again.
        let value = args.get(1).copied().unwrap_or(Value::UNDEFINED);
        self.push_map_entry(this, key, key_hash, value);
        Ok(value)
    }

    /// `Map.prototype.getOrInsertComputed`: the value of `key`, or the result of `args[1]` on
    /// `key` inserted when it is absent.
    fn map_get_or_insert_computed(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.require_brand(p, this, Brand::Map, "Map method")?;
        let key = args.first().copied().unwrap_or(Value::UNDEFINED);
        let callback = args.get(1).copied().unwrap_or(Value::UNDEFINED);
        if !self.is_function(callback) {
            return Err(self.type_error(
                p,
                "Map.prototype.getOrInsertComputed callback is not callable".into(),
            ));
        }
        let key_hash = self.same_value_zero_hash(key);
        if let Some(found) = self.map_value_of(this, key, key_hash) {
            return Ok(found);
        }
        let canonical_key = canonicalize_keyed_collection_key(key);
        let computed = self.call_value(p, callback, Value::UNDEFINED, &[canonical_key])?;
        // The callback may have inserted the key: only then is the miss stale.
        if !self.overwrite_present_map_value(this, key, key_hash, computed) {
            self.push_map_entry(this, key, key_hash, computed);
        }
        Ok(computed)
    }

    /// The value of the entry `key` of the Map `this`, whose hash of `key` is `key_hash`.
    fn map_value_of(&self, this: Value, key: Value, key_hash: u64) -> Option<Value> {
        let index = self.map_entry_index_hashed(this, key, key_hash)?;
        self.heap
            .map_entries(this)
            .map(|entries| entries.value_at(index))
    }

    /// Overwrites the value of `key` when the key is present now, returning whether it was.
    fn overwrite_present_map_value(
        &mut self,
        this: Value,
        key: Value,
        key_hash: u64,
        value: Value,
    ) -> bool {
        let Some(index) = self.map_entry_index_hashed(this, key, key_hash) else {
            return false;
        };
        self.heap
            .with_map_entries_mut(this, |entries| entries.set_value(index, value));
        true
    }

    /// Appends the entry `key` → `value` to the Map `this`, whose hash of `key` is `key_hash`.
    fn push_map_entry(&mut self, this: Value, key: Value, key_hash: u64, value: Value) {
        self.heap
            .with_map_entries_mut(this, |entries| entries.push((key, value), key_hash));
    }

    /// Visits a Map's or Set's live entries in order, as `forEach` does: entries added during
    /// the walk are visited and entries deleted before their turn are not. `visit` receives
    /// a Map entry's key and value or a Set value and `None`, and returns whether to go on.
    pub(in crate::vm) fn walk_collection(
        &mut self,
        collection: Value,
        mut visit: impl FnMut(&mut Self, Value, Option<Value>) -> Result<bool, JsError>,
    ) -> Result<(), JsError> {
        self.heap.set_collection_walk(collection, true);
        let mut slot = 0;
        let result = loop {
            let next = self.next_collection_entry(collection, slot);
            let Some((found, key, value)) = next else {
                break Ok(());
            };
            slot = found + 1;
            match visit(self, key, value) {
                Ok(true) => {}
                outcome => break outcome.map(drop),
            }
        };
        self.heap.set_collection_walk(collection, false);
        result
    }

    /// The next live entry of the Map or Set `collection` at or after `slot`: its slot, its key
    /// and, for a Map, its value (a Set's value is the key).
    fn next_collection_entry(
        &self,
        collection: Value,
        slot: usize,
    ) -> Option<(usize, Value, Option<Value>)> {
        match self.heap.map_entries(collection) {
            Some(entries) => entries
                .next_live(slot)
                .map(|(found, (key, value))| (found, key, Some(value))),
            None => self
                .heap
                .set_entries(collection)?
                .next_live(slot)
                .map(|(found, value)| (found, value, None)),
        }
    }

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
