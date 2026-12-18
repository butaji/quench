//! The serial heap as the records a trace walk marks and reads (`TraceSpace for Heap`).

use super::*;

impl TraceSpace for Heap {
    type Extras = ExtrasArena;
    type Elements = ElementArena;
    type Runs = EnvironmentRuns;

    fn mark_environment(&self, id: RecordId) -> bool {
        self.environment_records.mark_if_new(id)
    }

    fn mark_string(&self, id: RecordId) -> bool {
        self.string_records.mark_if_new(id)
    }

    fn mark_small_string(&self, local: RecordId) -> bool {
        self.small_strings.mark_if_new(local)
    }

    fn mark_array(&self, id: RecordId) -> bool {
        self.array_records.mark_if_new(id)
    }

    fn array(&self, id: RecordId) -> &ArrayObject {
        // SAFETY: the caller marked this direct Array Value, which names an initialized record.
        unsafe { self.array_records.get_live(id) }
    }

    fn mark_object(&self, id: RecordId) -> bool {
        self.object_records.mark_if_new(id)
    }

    fn object(&self, id: RecordId) -> &Object {
        // SAFETY: the caller marked this direct object Value, which names an initialized record.
        unsafe { self.object_records.get_live(id) }
    }

    fn mark_legacy(&self, index: usize) -> bool {
        Self::mark_serial(&self.marks, index)
    }

    fn legacy_cell(&self, index: usize) -> Option<&Cell> {
        if index >= self.slots.len() {
            return None;
        }
        // SAFETY: the bound proves the flat slot index is initialized.
        unsafe { self.slots.get_unchecked(index).cell.as_ref() }
    }

    fn mark_leaf(&self, _child: Value, _parts: &mut VisitParts<'_>) -> bool {
        // The serial walk pushes each child onto the work list.
        false
    }

    fn string(&self, id: RecordId) -> &StringRecord {
        // SAFETY: the caller names a live string, which a reachable Value or record holds.
        unsafe { self.string_records.get_live(id) }
    }

    fn small_parts(&self, local: RecordId) -> &SmallParts {
        // SAFETY: the caller marked this small string, which names an initialized record.
        unsafe { self.small_strings.get_live(local) }
    }

    fn string_parts(&self) -> impl Deref<Target = Slab<Parts>> + '_ {
        // A mark walk holds no borrow of the parts mutably (a read writes parts out between walks).
        self.string_parts.borrow()
    }

    fn mark_wasm_gc(&self, id: RecordId) -> bool {
        self.wasm_gc_records.mark_if_new(id)
    }

    fn environment_record(&self, id: RecordId) -> Option<&EnvironmentRecord> {
        // SAFETY: a direct environment Value names an initialized record while it is live.
        Some(unsafe { self.environment_records.get_live(id) })
    }

    fn scope_of(&self, environment: &EnvironmentRecord) -> ScopeView<'_> {
        self.scope_view(environment.scope)
    }

    fn environment_runs(&self) -> &EnvironmentRuns {
        &self.environment_runs
    }

    fn wasm_gc(&self, id: RecordId) -> &WasmGcRecord {
        // SAFETY: the caller marked this direct Wasm GC Value, which names an initialized record.
        unsafe { self.wasm_gc_records.get_live(id) }
    }

    fn mark_symbol(&self, id: RecordId) -> bool {
        self.symbol_records.mark_if_new(id)
    }

    fn mark_vector(&self, id: RecordId) -> bool {
        self.v128_records.mark_if_new(id)
    }

    fn mark_iterator(&self, id: RecordId) -> bool {
        self.iterator_records.mark_if_new(id)
    }

    fn mark_function(&self, id: RecordId) -> bool {
        self.function_records.mark_if_new(id)
    }

    fn function(&self, id: RecordId) -> &FunctionRecord {
        // SAFETY: the caller marked this direct function Value, which names an initialized record.
        unsafe { self.function_records.get_live(id) }
    }

    fn function_realm(&self, function: &FunctionRecord) -> Option<Value> {
        let index = function.realm_index();
        (index != 0).then(|| self.function_realms.realm(index))
    }

    fn mark_collection(&self, id: RecordId) -> bool {
        self.collection_records.mark_if_new(id)
    }

    fn mark_promise(&self, id: RecordId) -> bool {
        self.promise_records.mark_if_new(id)
    }

    fn mark_await(&self, id: RecordId) -> bool {
        self.await_records.mark_if_new(id)
    }

    fn iterator(&self, id: RecordId) -> &IteratorRecord {
        // SAFETY: the caller marked this direct iterator Value, which names an initialized record.
        unsafe { self.iterator_records.get_live(id) }
    }

    fn collection(&self, id: RecordId) -> &CollectionRecord {
        // SAFETY: the caller marked this direct collection Value, which names an initialized record.
        unsafe { self.collection_records.get_live(id) }
    }

    fn promise(&self, id: RecordId) -> &PromiseCell {
        // SAFETY: the caller marked this direct promise Value, which names an initialized record.
        unsafe { self.promise_records.get_live(id) }
    }

    fn await_state(&self, id: RecordId) -> &AwaitState {
        // SAFETY: the caller marked this direct await Value, which names an initialized record.
        unsafe { self.await_records.get_live(id) }
    }

    fn properties(&self) -> &ValueArena {
        &self.properties
    }

    fn extras(&self) -> &ExtrasArena {
        &self.extras_arena
    }

    fn elements(&self) -> &ElementArena {
        &self.element_arena
    }

    fn iterator_helpers(&self) -> &Slab<Box<IteratorHelper>> {
        &self.iterator_helpers
    }

    fn generators(&self) -> &Slab<Box<GeneratorRecord>> {
        &self.generators
    }

    fn collection_arenas(&self) -> CollectionReader {
        self.collection_arenas.reader()
    }

    fn promise_rare(&self) -> &PromiseRareTable {
        &self.promise_rare
    }

    fn mark_test(&self) -> impl Fn(Value) -> bool + '_ {
        let marks = mark_bits!(self);
        move |value| marks.is_marked(value)
    }
}
