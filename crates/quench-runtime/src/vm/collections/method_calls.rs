//! Map and Set builtins: method calls.

use super::*;
use crate::vm::native_family::native_family;

mod iterator_natives;
mod map_natives;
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
        MapSet => WeakMapSet,
        MapDelete => WeakMapDelete,
        MapGetOrInsert => WeakMapGetOrInsert,
        MapGetOrInsertComputed => WeakMapGetOrInsertComputed,
        SetAdd => WeakSetAdd,
        SetDelete => WeakSetDelete,
        RefDeref => WeakRefDeref,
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

/// The lazy Iterator.prototype helpers: `map`, `filter`, `take`, `drop` and `flatMap`.
macro_rules! iterator_lazy_natives {
    () => {
        IteratorNative::IteratorMap | IteratorNative::IteratorFilter | IteratorNative::IteratorTake |
        IteratorNative::IteratorDrop | IteratorNative::IteratorFlatMap
    };
}

/// The eager Iterator.prototype consumers: `reduce`, `toArray`, `forEach`, `every`, `find` and `some`.
macro_rules! iterator_terminal_natives {
    () => {
        IteratorNative::IteratorReduce | IteratorNative::IteratorToArray |
        IteratorNative::IteratorForEach | IteratorNative::IteratorEvery |
        IteratorNative::IteratorFind | IteratorNative::IteratorSome
    };
}

/// The Iterator statics: `concat`, `zip` and `zipKeyed`.
macro_rules! iterator_static_natives {
    () => {
        IteratorNative::IteratorConcat | IteratorNative::IteratorZip |
        IteratorNative::IteratorZipKeyed
    };
}

/// The iterator and iterator-helper natives the protocol and helper methods of an iterator run.
macro_rules! iterator_protocol_natives {
    () => {
        IteratorNative::IteratorNext | IteratorNative::StringIteratorNext |
        IteratorNative::RegExpStringIteratorNext | IteratorNative::IteratorProtocolNext |
        IteratorNative::IteratorProtocolReturn | IteratorNative::IteratorFrom |
        IteratorNative::IteratorDispose | IteratorNative::IteratorHelperNext |
        IteratorNative::IteratorHelperReturn
    };
}

/// The Iterator.prototype accessors, and `ArrayIterator`'s next.
macro_rules! iterator_accessor_natives {
    () => {
        IteratorNative::IteratorPrototypeConstructorGetter |
        IteratorNative::IteratorPrototypeToStringTagGetter |
        IteratorNative::IteratorPrototypeConstructorSetter |
        IteratorNative::IteratorPrototypeToStringTagSetter | IteratorNative::ArrayIteratorNext
    };
}

/// The generator and async generator natives, and the iterator completions that return or throw
/// through them.
macro_rules! iterator_generator_natives {
    () => {
        IteratorNative::IteratorClose | IteratorNative::IteratorSelf |
        IteratorNative::AsyncIteratorSelf | IteratorNative::IteratorReturn |
        IteratorNative::IteratorThrow | IteratorNative::GeneratorNext |
        IteratorNative::GeneratorReturn | IteratorNative::GeneratorThrow |
        IteratorNative::AsyncGeneratorNext | IteratorNative::AsyncGeneratorReturn |
        IteratorNative::AsyncGeneratorThrow
    };
}

/// Every other iterator, iterator-helper, generator and async generator native: none of the
/// lazy, terminal or static handlers takes it.
macro_rules! iterator_plain_natives {
    () => {
        $crate::vm::collections::method_calls::iterator_protocol_natives!()
            | $crate::vm::collections::method_calls::iterator_accessor_natives!()
            | $crate::vm::collections::method_calls::iterator_generator_natives!()
    };
}

pub(crate) use {
    iterator_accessor_natives, iterator_generator_natives, iterator_lazy_natives,
    iterator_plain_natives, iterator_protocol_natives, iterator_static_natives,
    iterator_terminal_natives,
};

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
    /// Whether `native` is a collection native: a member of one of the families above.
    pub(in crate::vm) fn is_collection_native(native: Native) -> bool {
        CollectionCall::of(native).is_some()
    }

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

    #[cfg_attr(not(stencil_build), inline(never))]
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
    #[cfg_attr(not(stencil_build), inline(never))]
    fn collection_lookup(
        &mut self,
        p: &ResidualProgram,
        native: LookupNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let key = args.first().copied().unwrap_or(Value::UNDEFINED);
        if self.call.declined_fast.take() != Some(Native::from(native))
            && let Some(found) = self.pure_lookup_member(native, this, key)
        {
            return Ok(found);
        }
        let (brand, subject) = native.brand();
        self.require_brand(p, this, brand, subject)?;
        self.pure_lookup_member(native, this, key)
            .ok_or_else(|| self.incompatible_receiver(p, subject))
    }

    #[cfg_attr(not(stencil_build), inline(never))]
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
