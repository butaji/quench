//! The marks of the kinds a parallel round does not visit inline: iterators, collections,
//! promises, await states, vectors, environments, symbols, Wasm GC objects and legacy cells
//! (`ParallelMarkView::mark_rare_value`).
use super::*;

impl<'heap> ParallelMarkView<'heap> {
    /// `mark_value` for the kinds it does not visit inline (iterators, collections, promises,
    /// awaits, vectors, environments, symbols, Wasm GC objects and legacy cells), with the same
    /// visit. Out of line, so the common visit stays small.
    #[inline(never)]
    pub(super) fn mark_rare_value(
        &self,
        value: Value,
        reference: HeapReference,
        work: &mut Vec<Value>,
        batch: &mut ParallelMarkBatch,
        parallel_object_roots: Option<&ParallelObjectRootTrace<'_>>,
        trace_kind: GcTraceKind,
        last_proto: &mut PushedProtos,
    ) {
        if let Some(kind) = self.mark_rare_kind(
            value,
            reference,
            work,
            batch,
            parallel_object_roots,
            trace_kind,
            last_proto,
        ) {
            batch.count_marked(kind);
        }
    }

    /// The kind `mark_rare_value` marks `reference` as, once marked: `None` where it was marked
    /// already, or set aside for the collector's serial visit.
    fn mark_rare_kind(
        &self,
        value: Value,
        reference: HeapReference,
        work: &mut Vec<Value>,
        batch: &mut ParallelMarkBatch,
        parallel_object_roots: Option<&ParallelObjectRootTrace<'_>>,
        trace_kind: GcTraceKind,
        last_proto: &mut PushedProtos,
    ) -> Option<CellKind> {
        match reference {
            HeapReference::IteratorRecord(id) => self.mark_rare_iterator(
                value,
                id,
                work,
                batch,
                parallel_object_roots,
                trace_kind,
                last_proto,
            ),
            HeapReference::CollectionRecord(id) => self.mark_rare_collection(
                value,
                id,
                work,
                batch,
                parallel_object_roots,
                trace_kind,
                last_proto,
            ),
            HeapReference::PromiseRecord(id) => self.mark_rare_promise(
                value,
                id,
                work,
                batch,
                parallel_object_roots,
                trace_kind,
                last_proto,
            ),
            HeapReference::AwaitRecord(id) => self.mark_rare_await(id, work),
            // A vector holds no heap edges: marking one is the whole visit.
            HeapReference::V128Record(id) => self.mark_rare_vector(id),
            HeapReference::EnvironmentRecord(id) => {
                self.mark_rare_environment(value, id, work, batch, last_proto)
            }
            // A symbol holds no edges: marking it is the whole visit, and a weak key may wait on it.
            HeapReference::SymbolRecord(id) => self.mark_rare_symbol(value, id, batch),
            // A Wasm GC object's payload holds the references it keeps: marking it pushes them.
            HeapReference::WasmGcRecord(id) => self.mark_rare_wasm_gc(value, id, work, batch),
            HeapReference::LegacySlot(index) => self.mark_rare_legacy_cell(
                value,
                index,
                work,
                batch,
                parallel_object_roots,
                trace_kind,
                last_proto,
            ),
            HeapReference::ObjectRecord(_)
            | HeapReference::ArrayRecord(_)
            | HeapReference::FunctionRecord(_)
            | HeapReference::StringRecord(_) => {
                unreachable!("mark_value visits objects, arrays, functions and strings inline")
            }
        }
    }

    /// `mark_rare_value` of an iterator: marked with its object children and edges. `None` where
    /// it was marked already.
    fn mark_rare_iterator(
        &self,
        value: Value,
        id: RecordId,
        work: &mut Vec<Value>,
        batch: &mut ParallelMarkBatch,
        parallel_object_roots: Option<&ParallelObjectRootTrace<'_>>,
        trace_kind: GcTraceKind,
        last_proto: &mut PushedProtos,
    ) -> Option<CellKind> {
        if !self.iterators.mark_if_new(id) {
            return None;
        }
        // SAFETY: this view just marked the occupied record.
        let iterator = unsafe { self.iterators.get(id) };
        Heap::object_children(
            value,
            &iterator.object,
            self.properties,
            work,
            &mut rare_object_roots(parallel_object_roots, &mut batch.object_roots),
            trace_kind,
            last_proto,
        );
        Heap::iterator_edges(iterator, work);
        self.note_marked_key(value, batch);
        Some(CellKind::Iterator)
    }

    /// `mark_rare_value` of a collection: marked with its object children and entries.
    fn mark_rare_collection(
        &self,
        value: Value,
        id: RecordId,
        work: &mut Vec<Value>,
        batch: &mut ParallelMarkBatch,
        parallel_object_roots: Option<&ParallelObjectRootTrace<'_>>,
        trace_kind: GcTraceKind,
        last_proto: &mut PushedProtos,
    ) -> Option<CellKind> {
        if !self.collections.mark_if_new(id) {
            return None;
        }
        // SAFETY: this view just marked the occupied record.
        let collection = unsafe { self.collections.get(id) };
        Heap::object_children(
            value,
            &collection.object,
            self.properties,
            work,
            &mut rare_object_roots(parallel_object_roots, &mut batch.object_roots),
            trace_kind,
            last_proto,
        );
        Heap::collection_edges(&collection.entries, work);
        self.note_marked_key(value, batch);
        Some(collection.cell_kind())
    }

    /// `mark_rare_value` of a promise: marked with its object children and roots.
    fn mark_rare_promise(
        &self,
        value: Value,
        id: RecordId,
        work: &mut Vec<Value>,
        batch: &mut ParallelMarkBatch,
        parallel_object_roots: Option<&ParallelObjectRootTrace<'_>>,
        trace_kind: GcTraceKind,
        last_proto: &mut PushedProtos,
    ) -> Option<CellKind> {
        if !self.promises.mark_if_new(id) {
            return None;
        }
        // SAFETY: this view just marked the occupied record.
        let promise = unsafe { self.promises.get(id) };
        Heap::object_children(
            value,
            &promise.object,
            self.properties,
            work,
            &mut rare_object_roots(parallel_object_roots, &mut batch.object_roots),
            trace_kind,
            last_proto,
        );
        promise.record.append_roots(work);
        self.note_marked_key(value, batch);
        Some(CellKind::Object)
    }

    /// `mark_rare_value` of an await state: marked with its roots.
    fn mark_rare_await(&self, id: RecordId, work: &mut Vec<Value>) -> Option<CellKind> {
        if !self.awaits.mark_if_new(id) {
            return None;
        }
        // SAFETY: this view just marked the occupied record.
        unsafe { self.awaits.get(id) }.extend_roots(work);
        Some(CellKind::AwaitState)
    }

    /// `mark_rare_value` of a vector: marked, and nothing more.
    fn mark_rare_vector(&self, id: RecordId) -> Option<CellKind> {
        if !self.v128s.mark_if_new(id) {
            return None;
        }
        Some(CellKind::WasmV128)
    }

    /// `mark_rare_value` of an environment: marked with its children, or set aside for the
    /// collector's serial visit when its readers read what their closures read.
    fn mark_rare_environment(
        &self,
        value: Value,
        id: RecordId,
        work: &mut Vec<Value>,
        batch: &mut ParallelMarkBatch,
        last_proto: &mut PushedProtos,
    ) -> Option<CellKind> {
        if !self.environments.occupied(id) {
            return None;
        }
        // SAFETY: occupied, and no record is written or freed while the view lives.
        let environment = unsafe { self.environments.get(id) };
        // Environments read by what their readers read are traced serially after the round.
        if self.reads_closures || self.projection_function == Some(environment.function) {
            batch.environments.push(value);
            return None;
        }
        if !self.environments.mark_if_new(id) {
            return None;
        }
        Heap::environment_children(environment, work, last_proto);
        Some(CellKind::Environment)
    }

    /// `mark_rare_value` of a symbol: marked, and a weak key may wait on it.
    fn mark_rare_symbol(
        &self,
        value: Value,
        id: RecordId,
        batch: &mut ParallelMarkBatch,
    ) -> Option<CellKind> {
        if !self.symbols.mark_if_new(id) {
            return None;
        }
        self.note_marked_key(value, batch);
        Some(CellKind::Symbol)
    }

    /// `mark_rare_value` of a Wasm GC object: marked with the references its payload keeps.
    fn mark_rare_wasm_gc(
        &self,
        value: Value,
        id: RecordId,
        work: &mut Vec<Value>,
        batch: &mut ParallelMarkBatch,
    ) -> Option<CellKind> {
        if !self.wasm_gcs.occupied(id) {
            return None;
        }
        // SAFETY: occupied, and no record is written or freed while the view lives.
        let record = unsafe { self.wasm_gcs.get(id) };
        if !self.wasm_gcs.mark_if_new(id) {
            return None;
        }
        record.trace_children(work);
        // A weak map's value may wait on the object as its key.
        self.note_marked_key(value, batch);
        Some(CellKind::WasmGc)
    }

    /// `mark_rare_value` of a legacy cell: marked with its children, or set aside as a weak map's
    /// owner.
    fn mark_rare_legacy_cell(
        &self,
        value: Value,
        index: u32,
        work: &mut Vec<Value>,
        batch: &mut ParallelMarkBatch,
        parallel_object_roots: Option<&ParallelObjectRootTrace<'_>>,
        trace_kind: GcTraceKind,
        last_proto: &mut PushedProtos,
    ) -> Option<CellKind> {
        let index = index as usize;
        let Some(cell) = self.cell(index) else {
            return None;
        };
        if !self.mark_slot_if_new(index) {
            return None;
        }
        Heap::children(
            value,
            cell,
            self.properties,
            work,
            &mut rare_object_roots(parallel_object_roots, &mut batch.object_roots),
            trace_kind,
            last_proto,
        );
        if matches!(cell, Cell::WeakMap { .. }) {
            batch.ephemeron_owners.push(value);
        } else {
            self.note_marked_key(value, batch);
        }
        Some(Heap::cell_kind(cell))
    }
}

/// The object roots a rare kind's visit hands on: to the round's trace when it has one, else to
/// the batch's deferred list.
fn rare_object_roots<'a>(
    parallel: Option<&'a ParallelObjectRootTrace<'_>>,
    deferred: &'a mut Vec<(Value, u32, bool)>,
) -> impl FnMut(GcTraceKind, Value, u32, bool, &mut Vec<Value>) + 'a {
    move |kind: GcTraceKind, owner: Value, shape: u32, prototype: bool, roots: &mut Vec<Value>| {
        match parallel {
            Some(trace) => trace.append(kind, owner, shape, prototype, roots),
            None => deferred.push((owner, shape, prototype)),
        }
    }
}
