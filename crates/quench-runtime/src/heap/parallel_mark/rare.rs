//! The marks of the kinds a parallel round does not visit inline: iterators, collections,
//! promises, await states, vectors, environments, symbols, Wasm GC objects and legacy cells
//! (`ParallelMarkView::mark_rare_value`).
use super::visit::{Visit, object_roots_sink};
use super::*;
use crate::heap::trace_walk::{self, TraceSpace};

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
            | HeapReference::SymbolRecord(_) => {
                let mut space = *self;
                trace_walk::trace_kind(&mut space, value, reference, visit);
            }
            HeapReference::CollectionRecord(id) => self.mark_rare_collection(value, id, visit),
            HeapReference::PromiseRecord(id) => self.mark_rare_promise(value, id, visit),
            HeapReference::AwaitRecord(id) => self.mark_rare_await(id, visit.work),
            HeapReference::EnvironmentRecord(id) => self.mark_rare_environment(value, id, visit),
            // A Wasm GC object's payload holds the references it keeps: marking it pushes them.
            HeapReference::WasmGcRecord(id) => {
                self.mark_rare_wasm_gc(value, id, visit.work, visit.batch)
            }
            HeapReference::LegacySlot(index) => self.mark_rare_legacy_cell(value, index, visit),
            HeapReference::ObjectRecord(_)
            | HeapReference::ArrayRecord(_)
            | HeapReference::FunctionRecord(_)
            | HeapReference::StringRecord(_) => {
                unreachable!("mark_value visits objects, arrays, functions and strings inline")
            }
        }
    }

    /// `mark_rare_value` of a collection: marked with its object children and entries.
    fn mark_rare_collection(&self, value: Value, id: RecordId, visit: &mut Visit<'_>) {
        if !self.collections.mark_if_new(id) {
            return;
        }
        // SAFETY: this view just marked the occupied record.
        let collection = unsafe { self.collections.get(id) };
        visit.object_children(value, &collection.object, self.properties, &self.extras, &self.elements);
        Heap::collection_edges(self.collection_arenas, collection, visit.work);
        self.note_marked_key(value, visit.batch);
    }

    /// `mark_rare_value` of a promise: marked with its object children and roots.
    fn mark_rare_promise(&self, value: Value, id: RecordId, visit: &mut Visit<'_>) {
        if !self.promises.mark_if_new(id) {
            return;
        }
        // SAFETY: this view just marked the occupied record.
        let promise = unsafe { self.promises.get(id) };
        visit.object_children(value, &promise.object, self.properties, &self.extras, &self.elements);
        promise.record.append_roots(self.promise_rare, visit.work);
        self.note_marked_key(value, visit.batch);
    }

    /// `mark_rare_value` of an await state: marked with its roots.
    fn mark_rare_await(&self, id: RecordId, work: &mut Vec<Value>) {
        if !self.awaits.mark_if_new(id) {
            return;
        }
        // SAFETY: this view just marked the occupied record.
        unsafe { self.awaits.get(id) }.extend_roots(work);
    }

    /// `mark_rare_value` of an environment: marked with its children, or set aside for the
    /// collector's serial visit when its readers read what their closures read.
    fn mark_rare_environment(&self, value: Value, id: RecordId, visit: &mut Visit<'_>) {
        if !self.environments.occupied(id) {
            return;
        }
        // SAFETY: occupied, and no record is written or freed while the view lives.
        let environment = unsafe { self.environments.get(id) };
        // Environments read by what their readers read are traced serially after the round.
        if self.reads_closures || self.projection_function == Some(environment.function) {
            visit.batch.environments.push(value);
            return;
        }
        if !self.environments.mark_if_new(id) {
            return;
        }
        let scope = crate::heap::environment_scopes::scope_view_in(self.environment_scopes, environment.scope);
        Heap::environment_children(environment, scope, &self.environments_runs, visit.work, visit.last_proto);
    }

    /// `mark_rare_value` of a Wasm GC object: marked with the references its payload keeps.
    fn mark_rare_wasm_gc(
        &self,
        value: Value,
        id: RecordId,
        work: &mut Vec<Value>,
        batch: &mut ParallelMarkBatch,
    ) {
        if !self.wasm_gcs.occupied(id) {
            return;
        }
        // SAFETY: occupied, and no record is written or freed while the view lives.
        let record = unsafe { self.wasm_gcs.get(id) };
        if !self.wasm_gcs.mark_if_new(id) {
            return;
        }
        record.trace_children(work);
        // A weak map's value may wait on the object as its key.
        self.note_marked_key(value, batch);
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

    fn mark_symbol(&mut self, id: RecordId) -> bool {
        self.symbols.mark_if_new(id)
    }

    fn mark_vector(&mut self, id: RecordId) -> bool {
        self.v128s.mark_if_new(id)
    }

    fn mark_iterator(&mut self, id: RecordId) -> bool {
        self.iterators.mark_if_new(id)
    }

    fn iterator(&self, id: RecordId) -> &IteratorRecord {
        // SAFETY: the walk marked this record in this view before reading it.
        unsafe { self.iterators.get(id) }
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

    /// A parallel walk defers weak entries to the collector (`Visit::weak_entry`), which
    /// never asks which values are marked.
    fn mark_test(&self) -> impl Fn(Value) -> bool + '_ {
        |_| unreachable!("a parallel walk defers its weak entries to the collector")
    }
}
