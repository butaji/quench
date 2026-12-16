//! Map, Set and Symbol, reached through the heap rather than by matching `Cell`
//! variants at each site. Every caller asks the heap for the record it means, so the
//! storage behind these accessors can move without touching a single call site. Each of
//! them is a record of its own family (`Heap::collection_records`, `Heap::symbol_records`).
//!
//! A Map's or Set's entries are read through an `EntriesView` built from the arenas and the
//! record's `ArenaEntries`. Changes go through `with_map_entries_mut` and `with_set_entries_mut`,
//! which store the record back and charge the payload it grew by.

use super::super::collection_entries::{CollectionArenas, payload_bytes_of, release_entries};
use super::super::{
    ArenaEntries, ArenaEntry, CollectionRecord, EntriesView, EntriesViewMut, Heap, Object,
    SymbolData, SymbolKind, WasmGcRecord,
};
use crate::value::Value;

/// Runs `change` on a view of `entries`, stores the record back, and returns the result with the
/// payload the entries grew by.
fn change_entries<T: ArenaEntry, R, F>(
    arenas: &mut CollectionArenas,
    entries: &mut ArenaEntries,
    change: F,
) -> (R, usize)
where
    F: FnOnce(&mut EntriesViewMut<'_, T>) -> R,
{
    let before = payload_bytes_of(entries);
    let mut view = EntriesViewMut::new(arenas, *entries);
    let result = change(&mut view);
    *entries = view.into_entries();
    (result, payload_bytes_of(entries).saturating_sub(before))
}

impl Heap {
    /// A Map's or Set's record (`CollectionRecord`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn collection(&self, value: Value) -> Option<&CollectionRecord> {
        let record_id = value.direct_collection_index()?;
        // SAFETY: a direct-collection Value names an initialized collection record.
        Some(unsafe { self.collection_records.get_live(record_id) })
    }

    /// The arenas and the entries record of the Map or Set `value`, borrowed apart; `None` for
    /// any other value. Past the write barrier.
    fn collection_parts(
        &mut self,
        value: Value,
    ) -> Option<(&mut CollectionArenas, &mut ArenaEntries)> {
        let record_id = value.direct_collection_index()?;
        // SAFETY: a direct-collection Value names a live collection record; `&mut self` is exclusive.
        let record = unsafe { self.collection_records.get_live_mut(record_id) };
        Some((&mut self.collection_arenas, record.entries_mut()))
    }

    /// Whether `value` is a Map.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn is_map(&self, value: Value) -> bool {
        self.collection(value).is_some_and(CollectionRecord::is_map)
    }

    /// Whether `value` is a Set.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn is_set(&self, value: Value) -> bool {
        self.collection(value).is_some_and(|record| !record.is_map())
    }

    /// Whether `value` is a Symbol.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn is_symbol(&self, value: Value) -> bool {
        value.direct_symbol_index().is_some()
    }

    /// A Map's entries, read in place.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn map_entries(&self, value: Value) -> Option<EntriesView<'_, (Value, Value)>> {
        let record = self.collection(value)?;
        record
            .is_map()
            .then(|| EntriesView::new(&self.collection_arenas, *record.entries()))
    }

    /// A Set's entries, read in place.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn set_entries(&self, value: Value) -> Option<EntriesView<'_, Value>> {
        let record = self.collection(value)?;
        (!record.is_map()).then(|| EntriesView::new(&self.collection_arenas, *record.entries()))
    }

    /// Changes the entries of the Map `value` through `change`, past the write barrier, and
    /// charges what they grew toward the next collection. `None` for any other value.
    pub(crate) fn with_map_entries_mut<R>(
        &mut self,
        value: Value,
        change: impl FnOnce(&mut EntriesViewMut<'_, (Value, Value)>) -> R,
    ) -> Option<R> {
        let record_id = value.direct_collection_index()?;
        // SAFETY: a direct-collection Value names a live collection record; `&mut self` is exclusive.
        let record = unsafe { self.collection_records.get_live_mut(record_id) };
        if !record.is_map() {
            return None;
        }
        let (result, grown) = change_entries::<(Value, Value), R, _>(
            &mut self.collection_arenas,
            record.entries_mut(),
            change,
        );
        self.charge_payload_growth(grown);
        Some(result)
    }

    /// Changes the entries of the Set `value` through `change`, past the write barrier, and
    /// charges what they grew toward the next collection. `None` for any other value.
    pub(crate) fn with_set_entries_mut<R>(
        &mut self,
        value: Value,
        change: impl FnOnce(&mut EntriesViewMut<'_, Value>) -> R,
    ) -> Option<R> {
        let record_id = value.direct_collection_index()?;
        // SAFETY: a direct-collection Value names a live collection record; `&mut self` is exclusive.
        let record = unsafe { self.collection_records.get_live_mut(record_id) };
        if record.is_map() {
            return None;
        }
        let (result, grown) = change_entries::<Value, R, _>(
            &mut self.collection_arenas,
            record.entries_mut(),
            change,
        );
        self.charge_payload_growth(grown);
        Some(result)
    }

    /// Registers `iterator` with the Map or Set `collection`, returning how many are registered;
    /// 0 for any other value.
    pub(crate) fn register_collection_iterator(
        &mut self,
        collection: Value,
        iterator: Value,
    ) -> usize {
        match self.collection_parts(collection) {
            Some((arenas, entries)) => arenas.register_iterator(entries, iterator),
            None => 0,
        }
    }

    /// The iterators registered with the Map or Set `collection`, which the caller takes over;
    /// `None` for any other value.
    pub(crate) fn take_collection_iterators(&mut self, collection: Value) -> Option<Vec<Value>> {
        let (arenas, entries) = self.collection_parts(collection)?;
        Some(arenas.take_iterators(entries))
    }

    /// Starts (`active`) or ends a walk of the Map or Set `collection`, which holds slot positions
    /// while it runs.
    pub(crate) fn set_collection_walk(&mut self, collection: Value, active: bool) {
        let Some((_, entries)) = self.collection_parts(collection) else {
            return;
        };
        if active {
            entries.begin_walk();
        } else {
            entries.end_walk();
        }
    }

    /// Replaces the entries of the empty Map or Set `target` with a copy of `source`'s, of the same
    /// kind, in new runs; its keys are already distinct and canonical, so none is hashed again.
    /// `false`, with nothing written, when the kinds differ or `target` holds entries.
    pub(crate) fn copy_collection_entries(&mut self, target: Value, source: Value) -> bool {
        let (Some(source_id), Some(target_id)) = (
            source.direct_collection_index(),
            target.direct_collection_index(),
        ) else {
            return false;
        };
        // SAFETY: direct collection Values name live collection records.
        let from = unsafe { self.collection_records.get_live(source_id) };
        let to = unsafe { self.collection_records.get_live(target_id) };
        let copy = if from.is_map() != to.is_map() || to.entries().live_count() != 0 {
            None
        } else if from.is_map() {
            let source = *from.entries();
            Some(
                EntriesViewMut::<(Value, Value)>::new(&mut self.collection_arenas, source)
                    .duplicate(),
            )
        } else {
            let source = *from.entries();
            Some(EntriesViewMut::<Value>::new(&mut self.collection_arenas, source).duplicate())
        };
        let Some(copy) = copy else {
            return false;
        };
        let entries = unsafe { self.collection_records.get_live_mut(target_id) }.entries_mut();
        let before = payload_bytes_of(entries);
        release_entries(entries, &mut self.collection_arenas);
        *entries = copy;
        let grown = payload_bytes_of(entries).saturating_sub(before);
        self.charge_payload_growth(grown);
        true
    }

    /// The entries of a new Set, holding `entries`: distinct keys, each with its key's hash.
    pub(crate) fn set_entries_from_hashed(
        &mut self,
        entries: impl IntoIterator<Item = (Value, u64)>,
    ) -> ArenaEntries {
        EntriesViewMut::<Value>::from_hashed(&mut self.collection_arenas, entries)
    }

    /// A Symbol's data.
    #[quench_macros::test_visible]
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn symbol_data(&self, value: Value) -> Option<&SymbolData> {
        let record_id = value.direct_symbol_index()?;
        self.symbol_records
            .is_live(record_id)
            .then(|| unsafe { self.symbol_records.get_live(record_id) })
    }

    /// The Wasm GC object `value` names, read without the write barrier: reads take no barrier.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn wasm_gc(&self, value: Value) -> Option<&WasmGcRecord> {
        let record_id = value.direct_wasm_gc_index()?;
        self.wasm_gc_records
            .is_live(record_id)
            .then(|| unsafe { self.wasm_gc_records.get_live(record_id) })
    }

    /// The Wasm GC object `value` names, mutably, past the write barrier: for a write into its payload.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn wasm_gc_mut(&mut self, value: Value) -> Option<&mut WasmGcRecord> {
        let record_id = value.direct_wasm_gc_index()?;
        if !self.wasm_gc_records.is_live(record_id) {
            return None;
        }
        // SAFETY: a live direct Wasm GC Value names an initialized record; `&mut self` is exclusive.
        Some(unsafe { self.wasm_gc_records.get_live_mut(record_id) })
    }

    /// A new Map with `object` as its ordinary object part and `entries`.
    #[inline]
    pub(crate) fn alloc_map(&mut self, object: Object, entries: ArenaEntries) -> Value {
        self.alloc_collection(CollectionRecord::new(object, true, entries))
    }

    /// A new Set with `object` as its ordinary object part and `entries`.
    #[inline]
    pub(crate) fn alloc_set(&mut self, object: Object, entries: ArenaEntries) -> Value {
        self.alloc_collection(CollectionRecord::new(object, false, entries))
    }

    /// A new Map or Set record, admitted and charged as an object record is, with its entries'
    /// storage charged as `alloc` charges a collection's. The collection space holds
    /// `COLLECTION_RECORD_CAPACITY` (2^28) records, so a full space is a panic.
    fn alloc_collection(&mut self, record: CollectionRecord) -> Value {
        let payload = record.payload_bytes();
        self.admit_object_contents(&record.object);
        self.mark_prototype(record.object.proto());
        self.allocated += 1;
        let Ok(record_id) = self.collection_records.try_insert(record) else {
            panic!("collection records exhausted: the collection space holds 2^28 records");
        };
        let value = Value::direct_collection(record_id);
        self.charge_payload_growth(payload);
        value
    }

    /// A new Wasm GC object, as a record whose head names its payload. The payload is external
    /// bytes, charged as a description is (`alloc_symbol`) and uncharged when the record is swept.
    #[inline]
    pub(crate) fn alloc_wasm_gc(&mut self, record: WasmGcRecord) -> Value {
        let payload = record.fields().allocated_bytes();
        self.charge_allocation(0, payload);
        let Ok(record_id) = self.wasm_gc_records.try_insert(record) else {
            panic!("Wasm GC records exhausted: the space holds 2^27 records");
        };
        Value::direct_wasm_gc(record_id)
    }

    /// A new public Symbol with `description`, as a symbol record. Its description's text is
    /// stored in the string arenas and charged as external bytes, uncharged when swept.
    #[inline]
    pub fn alloc_symbol(&mut self, description: Option<impl AsRef<str>>) -> Value {
        self.alloc_symbol_of(description, SymbolKind::Public)
    }

    /// A new host-private Symbol with `description` (`alloc_symbol`, host-private).
    #[inline]
    pub(crate) fn alloc_host_private_symbol(&mut self, description: Option<impl AsRef<str>>) -> Value {
        self.alloc_symbol_of(description, SymbolKind::HostPrivate)
    }

    #[inline]
    fn alloc_symbol_of(&mut self, description: Option<impl AsRef<str>>, kind: SymbolKind) -> Value {
        let text = description.map(|text| self.string_arenas.store_text(text.as_ref()));
        let symbol = SymbolData::new(text, kind);
        self.charge_allocation(0, symbol.description_units());
        let Ok(record_id) = self.symbol_records.try_insert(symbol) else {
            panic!("symbol records exhausted: the symbol space holds 2^27 records");
        };
        Value::direct_symbol(record_id)
    }

    /// A Symbol's description as text: `Some(None)` for a symbol without one, `None` where
    /// `value` is not a live symbol.
    #[quench_macros::test_visible]
    pub(crate) fn symbol_description(&self, value: Value) -> Option<Option<String>> {
        let symbol = self.symbol_data(value)?;
        Some(symbol.has_description().then(|| self.string_arenas.text_string(symbol.description)))
    }
}
