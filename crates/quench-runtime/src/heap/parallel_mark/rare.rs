//! The marks of the kinds a parallel round does not visit inline: iterators, collections,
//! promises, await states, vectors, environments, symbols, Wasm GC objects and legacy cells
//! (`ParallelMarkView::mark_rare_value`).
use super::visit::{Visit, object_roots_sink};
use super::*;
use crate::heap::trace_walk::{self, TraceSpace, VisitParts};
use crate::heap::ScopeView;
use crate::heap::environment_scopes::scope_view_in;
use std::ops::Deref;

impl<'heap> ParallelMarkView<'heap> {
    /// `mark_value` for the kinds it does not visit inline (iterators, collections, promises,
    /// awaits, vectors, environments, symbols, Wasm GC objects and legacy cells), with the same
    /// visit. Out of line, so the common visit stays small.
    #[inline(never)]
    pub(super) fn mark_rare_value(
        &self,
        value: Value,
        reference: HeapReference,
        visit: &mut Visit<'_>,
    ) {
        match reference {
            HeapReference::IteratorRecord(_)
            | HeapReference::V128Record(_)
            | HeapReference::SymbolRecord(_)
            | HeapReference::CollectionRecord(_)
            | HeapReference::PromiseRecord(_)
            | HeapReference::AwaitRecord(_)
            | HeapReference::EnvironmentRecord(_)
            | HeapReference::WasmGcRecord(_) => trace_walk::trace_kind(self, value, reference, visit),
            HeapReference::LegacySlot(index) => self.mark_rare_legacy_cell(value, index, visit),
            HeapReference::ObjectRecord(_)
            | HeapReference::ArrayRecord(_)
            | HeapReference::FunctionRecord(_)
            | HeapReference::StringRecord(_) => {
                unreachable!("mark_value visits objects, arrays, functions and strings inline")
            }
        }
    }

    /// Whether `value` is marked so far in this view, read from the same mark words as the
    /// serial mark's (`MarkBits::is_marked`).
    fn is_marked(&self, value: Value) -> bool {
        match value.heap_reference() {
            Some(HeapReference::StringRecord(id)) => match small_strings::small_string_local(id) {
                Some(local) => self.small_strings.is_marked(local),
                None => self.strings.is_marked(id),
            },
            Some(HeapReference::LegacySlot(index)) => Heap::marked(self.marks, index as usize),
            Some(HeapReference::ObjectRecord(id)) => self.objects.is_marked(id),
            Some(HeapReference::ArrayRecord(id)) => self.arrays.is_marked(id),
            Some(HeapReference::FunctionRecord(id)) => self.functions.is_marked(id),
            Some(HeapReference::PromiseRecord(id)) => self.promises.is_marked(id),
            Some(HeapReference::AwaitRecord(id)) => self.awaits.is_marked(id),
            Some(HeapReference::IteratorRecord(id)) => self.iterators.is_marked(id),
            Some(HeapReference::CollectionRecord(id)) => self.collections.is_marked(id),
            Some(HeapReference::V128Record(id)) => self.v128s.is_marked(id),
            Some(HeapReference::EnvironmentRecord(id)) => self.environments.is_marked(id),
            Some(HeapReference::SymbolRecord(id)) => self.symbols.is_marked(id),
            Some(HeapReference::WasmGcRecord(id)) => self.wasm_gcs.is_marked(id),
            None => false,
        }
    }

    /// `mark_rare_value` of a legacy cell: marked with its children, or set aside as a weak map's
    /// owner.
    fn mark_rare_legacy_cell(&self, value: Value, index: u32, visit: &mut Visit<'_>) {
        let index = index as usize;
        let Some(cell) = self.cell(index) else {
            return;
        };
        if !self.mark_slot_if_new(index) {
            return;
        }
        Heap::children(
            value,
            cell,
            self.properties,
            &self.extras,
            &self.elements,
            self.promise_rare,
            visit.work,
            &mut object_roots_sink(visit.object_roots, &mut visit.batch.object_roots),
            visit.trace_kind,
            visit.last_proto,
        );
        if matches!(cell, Cell::WeakMap { .. }) {
            visit.batch.ephemeron_owners.push(value);
        } else {
            self.note_marked_key(value, visit.batch);
        }
    }
}

impl<'heap> TraceSpace for ParallelMarkView<'heap> {
    type Extras = ExtrasReader<'heap>;
    type Elements = ElementReader;
    type Runs = EnvironmentReader;

    fn mark_symbol(&self, id: RecordId) -> bool {
        self.symbols.mark_if_new(id)
    }

    fn mark_vector(&self, id: RecordId) -> bool {
        self.v128s.mark_if_new(id)
    }

    fn mark_iterator(&self, id: RecordId) -> bool {
        self.iterators.mark_if_new(id)
    }

    fn iterator(&self, id: RecordId) -> &IteratorRecord {
        // SAFETY: the walk marked this record in this view before reading it.
        unsafe { self.iterators.get(id) }
    }

    fn mark_collection(&self, id: RecordId) -> bool {
        self.collections.mark_if_new(id)
    }

    fn mark_promise(&self, id: RecordId) -> bool {
        self.promises.mark_if_new(id)
    }

    fn mark_await(&self, id: RecordId) -> bool {
        self.awaits.mark_if_new(id)
    }

    fn collection(&self, id: RecordId) -> &CollectionRecord {
        // SAFETY: the walk marked this record in this view before reading it.
        unsafe { self.collections.get(id) }
    }

    fn promise(&self, id: RecordId) -> &PromiseCell {
        // SAFETY: the walk marked this record in this view before reading it.
        unsafe { self.promises.get(id) }
    }

    fn await_state(&self, id: RecordId) -> &AwaitState {
        // SAFETY: the walk marked this record in this view before reading it.
        unsafe { self.awaits.get(id) }
    }

    fn collection_arenas(&self) -> CollectionReader {
        self.collection_arenas
    }

    fn promise_rare(&self) -> &PromiseRareTable {
        self.promise_rare
    }

    fn properties(&self) -> &ValueArena {
        self.properties
    }

    fn extras(&self) -> &ExtrasReader<'heap> {
        &self.extras
    }

    fn elements(&self) -> &ElementReader {
        &self.elements
    }

    fn iterator_helpers(&self) -> &BoxSlab<IteratorHelper> {
        self.iterator_helpers
    }

    fn generators(&self) -> &BoxSlab<GeneratorRecord> {
        self.generators
    }

    fn mark_test(&self) -> impl Fn(Value) -> bool + '_ {
        |value| self.is_marked(value)
    }

    fn mark_function(&self, id: RecordId) -> bool {
        self.functions.mark_if_new(id)
    }

    fn function(&self, id: RecordId) -> &FunctionRecord {
        // SAFETY: the walk marked this record in this view before reading it.
        unsafe { self.functions.get(id) }
    }

    fn mark_environment(&self, id: RecordId) -> bool {
        self.environments.mark_if_new(id)
    }

    fn mark_wasm_gc(&self, id: RecordId) -> bool {
        self.wasm_gcs.mark_if_new(id)
    }

    fn mark_string(&self, id: RecordId) -> bool {
        self.strings.mark_if_new(id)
    }

    fn mark_small_string(&self, local: RecordId) -> bool {
        self.small_strings.mark_if_new(local)
    }

    fn mark_array(&self, id: RecordId) -> bool {
        self.arrays.mark_if_new(id)
    }

    fn array(&self, id: RecordId) -> &ArrayObject {
        // SAFETY: the walk marked this array in this view before reading it.
        unsafe { self.arrays.get(id) }
    }

    fn mark_object(&self, id: RecordId) -> bool {
        self.objects.mark_if_new(id)
    }

    fn object(&self, id: RecordId) -> &Object {
        // SAFETY: the walk marked this object in this view before reading it.
        unsafe { self.objects.get(id) }
    }

    fn mark_leaf(&self, child: Value, parts: &mut VisitParts<'_>) -> bool {
        match child.heap_reference() {
            Some(HeapReference::StringRecord(string)) => {
                trace_walk::trace_string(self, string, parts.work);
                true
            }
            Some(HeapReference::ArrayRecord(array)) => self.mark_leaf_array_if_new(child, array, parts),
            _ => false,
        }
    }

    fn string(&self, id: RecordId) -> &StringRecord {
        // SAFETY: the walk names a live string, which no write or free reaches while the view lives.
        unsafe { self.strings.get(id) }
    }

    fn small_parts(&self, local: RecordId) -> &SmallParts {
        // SAFETY: the walk marked this small string in this view before reading it.
        unsafe { self.small_strings.get(local) }
    }

    fn string_parts(&self) -> impl Deref<Target = StringParts> + '_ {
        self.string_parts
    }

    fn environment_record(&self, id: RecordId) -> Option<&EnvironmentRecord> {
        if !self.environments.occupied(id) {
            return None;
        }
        // SAFETY: occupied, and no record is written or freed while the view lives.
        Some(unsafe { self.environments.get(id) })
    }

    fn scope_of(&self, environment: &EnvironmentRecord) -> ScopeView<'_> {
        scope_view_in(self.environment_scopes, environment.scope)
    }

    fn environment_runs(&self) -> &EnvironmentReader {
        &self.environments_runs
    }

    fn wasm_gc(&self, id: RecordId) -> &WasmGcRecord {
        // SAFETY: the walk marked this record in this view before reading it.
        unsafe { self.wasm_gcs.get(id) }
    }
}
