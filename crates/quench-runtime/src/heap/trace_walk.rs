//! One trace walk per record kind. The serial mark and the parallel mark each supply a
//! `MarkVisitor` (what a visit writes to) and a `TraceSpace` (the record marks and readers a
//! visit uses), and `trace_kind` holds the walk of each kind once.

use crate::vm::activation::GeneratorRecord;
use super::collection_entries::CollectionReader;
use super::element_arena::HeaderView;
use super::side_arena::RunRead;
use super::extras_arena::ExtrasRead;
use super::small_strings::{SmallParts, is_small_string, small_string_local};
use super::string_parts::for_each_held;
use super::string_parts::Held;
use super::string_record::StringRecord;
use super::*;
use std::ops::Deref;

mod heap_space;

/// The state a visit writes to: the work list and object roots of a child walk, the
/// prototypes pushed last, and the weak map entries a newly marked value may release.
pub(crate) trait MarkVisitor {
    /// Runs `f` on the parts a child walk writes to (`Heap::object_children` and its kin).
    fn with_parts<T>(&mut self, f: impl FnOnce(VisitParts<'_>) -> T) -> T;
    /// Releases the weak map values that wait on `value`, a newly marked value (`cell` is its
    /// legacy cell, when it has one). `is_marked` answers whether a value is marked.
    fn weak_entry(&mut self, value: Value, cell: Option<&Cell>, is_marked: &dyn Fn(Value) -> bool);
    /// Whether the environment `record_id` of `function` is left whole to the collector's
    /// environment trace, which is then the visit (`EnvironmentTrace::whole`).
    fn environment(&mut self, value: Value, record_id: RecordId, function: u32) -> bool;
    /// The closure environment edge of the newly marked function `id` (`EnvironmentTrace::closure`
    /// serially; the parallel mark records it for the collector while the trace reads closures).
    fn closure(&mut self, id: RecordId, function: &FunctionRecord);
}

/// The parts of a visitor a child walk writes to, borrowed apart from one another.
pub(crate) struct VisitParts<'a> {
    pub(crate) work: &'a mut Vec<Value>,
    pub(crate) object_roots: &'a mut dyn FnMut(GcTraceKind, Value, quench_edge::ShapeId, bool, &mut Vec<Value>),
    pub(crate) trace_kind: GcTraceKind,
    pub(crate) last_proto: &'a mut PushedProtos,
    /// The shape roots a parallel visit checks before it marks an array leaf (`mark_leaf_array_if_new`).
    pub(crate) shape_roots: Option<&'a ParallelObjectRootTrace<'a>>,
}

/// The records a trace walk marks and reads: one mark per family, and the readers the child
/// walks take. The serial heap and the parallel view each implement it.
pub(crate) trait TraceSpace {
    type Extras: ExtrasRead;
    type Elements: RunRead<HeaderView>;
    type Runs: EnvironmentRead;
    /// Marks a symbol, answering whether it was newly marked.
    fn mark_symbol(&self, id: RecordId) -> bool;
    /// Marks a vector, answering whether it was newly marked.
    fn mark_vector(&self, id: RecordId) -> bool;
    /// Marks an iterator, answering whether it was newly marked.
    fn mark_iterator(&self, id: RecordId) -> bool;
    /// Marks a collection, answering whether it was newly marked.
    fn mark_collection(&self, id: RecordId) -> bool;
    /// Marks a promise, answering whether it was newly marked.
    fn mark_promise(&self, id: RecordId) -> bool;
    /// Marks an await state, answering whether it was newly marked.
    fn mark_await(&self, id: RecordId) -> bool;
    /// Marks a function, answering whether it was newly marked.
    fn mark_function(&self, id: RecordId) -> bool;
    /// The realm `function` was created in when it is not the main realm (a root).
    fn function_realm(&self, function: &FunctionRecord) -> Option<Value>;
    /// Marks an environment, answering whether it was newly marked.
    fn mark_environment(&self, id: RecordId) -> bool;
    /// Marks a string record, answering whether it was newly marked.
    fn mark_string(&self, id: RecordId) -> bool;
    /// Marks a small string, answering whether it was newly marked.
    fn mark_small_string(&self, local: RecordId) -> bool;
    /// Marks an array, answering whether it was newly marked.
    fn mark_array(&self, id: RecordId) -> bool;
    /// Marks an object, answering whether it was newly marked.
    fn mark_object(&self, id: RecordId) -> bool;
    /// Marks the legacy slot `index`, answering whether it was newly marked.
    fn mark_legacy(&self, index: usize) -> bool;
    /// Marks a child of a walked object where the object walk finds it, answering whether it did
    /// (`Heap::object_children`); a child not marked here is pushed.
    fn mark_leaf(&self, child: Value, parts: &mut VisitParts<'_>) -> bool;
    /// Marks a Wasm GC object, answering whether it was newly marked.
    fn mark_wasm_gc(&self, id: RecordId) -> bool;
    /// The record of an environment, when one is live.
    fn environment_record(&self, id: RecordId) -> Option<&EnvironmentRecord>;
    /// The scope view of a live environment.
    fn scope_of(&self, environment: &EnvironmentRecord) -> ScopeView<'_>;
    fn environment_runs(&self) -> &Self::Runs;
    /// The record of a marked Wasm GC object.
    fn wasm_gc(&self, id: RecordId) -> &WasmGcRecord;
    /// The record of a marked array.
    fn array(&self, id: RecordId) -> &ArrayObject;
    /// The record of a marked object.
    fn object(&self, id: RecordId) -> &Object;
    /// The cell of the legacy slot `index`, when it holds one.
    fn legacy_cell(&self, index: usize) -> Option<&Cell>;
    /// The record of a live string: one a walk or the heap holds.
    fn string(&self, id: RecordId) -> &StringRecord;
    /// The parts of a marked small string.
    fn small_parts(&self, local: RecordId) -> &SmallParts;
    /// The parts and pieces of the strings that hold them out of their records, by slot.
    fn string_parts(&self) -> impl Deref<Target = Slab<Held>> + '_;
    /// The record of a marked function.
    fn function(&self, id: RecordId) -> &FunctionRecord;
    /// The record of a marked iterator.
    fn iterator(&self, id: RecordId) -> &IteratorRecord;
    /// The record of a marked collection.
    fn collection(&self, id: RecordId) -> &CollectionRecord;
    /// The record of a marked promise.
    fn promise(&self, id: RecordId) -> &PromiseCell;
    /// The state of a marked await.
    fn await_state(&self, id: RecordId) -> &AwaitState;
    fn properties(&self) -> &ValueArena;
    fn extras(&self) -> &Self::Extras;
    fn elements(&self) -> &Self::Elements;
    fn iterator_helpers(&self) -> &Slab<Box<IteratorHelper>>;
    fn generators(&self) -> &Slab<Box<GeneratorRecord>>;
    fn collection_arenas(&self) -> CollectionReader;
    fn promise_rare(&self) -> &PromiseRareTable;
    /// Answers whether a value is marked so far.
    fn mark_test(&self) -> impl Fn(Value) -> bool + '_;
}

/// The trace walk of a value of the kind `reference` names, marking it and pushing what it
/// keeps alive onto `v`. Every kind a value can name is walked here: the leaf kinds directly,
/// and the record kinds by `trace_record_kind`.
pub(crate) fn trace_kind<S: TraceSpace, V: MarkVisitor>(
    space: &S,
    value: Value,
    reference: HeapReference,
    v: &mut V,
) {
    match reference {
        HeapReference::SymbolRecord(id) => trace_symbol(space, value, id, v),
        // A vector holds no heap edges: marking it is the whole walk.
        HeapReference::V128Record(id) => {
            space.mark_vector(id);
        }
        HeapReference::LegacySlot(index) => trace_legacy_cell(space, value, index, v),
        HeapReference::StringRecord(id) => v.with_parts(|parts| trace_string(space, id, parts.work)),
        HeapReference::AwaitRecord(id) => trace_await(space, id, v),
        _ => trace_record_kind(space, value, reference, v),
    }
}

/// The walk of a value of a heap record kind: the object-like records and their environments.
fn trace_record_kind<S: TraceSpace, V: MarkVisitor>(
    space: &S,
    value: Value,
    reference: HeapReference,
    v: &mut V,
) {
    match reference {
        HeapReference::ObjectRecord(id) => trace_object(space, value, id, v),
        HeapReference::ArrayRecord(id) => trace_array(space, value, id, v),
        HeapReference::FunctionRecord(id) => trace_function(space, value, id, v),
        HeapReference::IteratorRecord(id) => trace_iterator(space, value, id, v),
        HeapReference::CollectionRecord(id) => trace_collection(space, value, id, v),
        HeapReference::PromiseRecord(id) => trace_promise(space, value, id, v),
        HeapReference::EnvironmentRecord(id) => trace_environment(space, value, id, v),
        HeapReference::WasmGcRecord(id) => trace_wasm_gc(space, value, id, v),
        _ => unreachable!("`trace_kind` walks the leaf kinds itself"),
    }
}

/// The walk of a symbol: marked, and its weak entries are told when it is newly marked.
fn trace_symbol<S: TraceSpace, V: MarkVisitor>(space: &S, value: Value, id: RecordId, v: &mut V) {
    if space.mark_symbol(id) {
        notify_marked(space, v, value);
    }
}

/// A newly marked `value` with no legacy cell: the weak map values that wait on it are told.
fn notify_marked<S: TraceSpace, V: MarkVisitor>(space: &S, v: &mut V, value: Value) {
    let marks = space.mark_test();
    v.weak_entry(value, None, &marks);
}

// AUDIT(TOD-2541 #67) open work order (do it, then delete this comment; never delete it unfixed): Remove trace_legacy_cell: ordinary objects have one representation, record space, so this legacy cell arm is deleted.
/// The walk of a legacy cell: its children, then its weak entry (a weak map is an owner
/// whatever it awaits, `MarkVisitor::weak_entry`).
fn trace_legacy_cell<S: TraceSpace, V: MarkVisitor>(space: &S, value: Value, index: u32, v: &mut V) {
    let index = index as usize;
    let Some(cell) = space.legacy_cell(index) else {
        return;
    };
    if !space.mark_legacy(index) {
        return;
    }
    v.with_parts(|mut parts| {
        Heap::children(
            value,
            cell,
            space.properties(),
            space.extras(),
            space.elements(),
            space.promise_rare(),
            parts.work,
            &mut parts.object_roots,
            parts.trace_kind,
            parts.last_proto,
        );
    });
    let marks = space.mark_test();
    v.weak_entry(value, Some(cell), &marks);
}

/// The walk of a direct object: its object children, its string and array children marked where
/// the object walk finds them (`TraceSpace::mark_leaf`), then the weak entries.
fn trace_object<S: TraceSpace, V: MarkVisitor>(space: &S, value: Value, id: RecordId, v: &mut V) {
    if !space.mark_object(id) {
        return;
    }
    let object = space.object(id);
    v.with_parts(|mut parts| {
        Heap::object_children(
            value,
            object,
            space.properties(),
            space.extras(),
            space.elements(),
            &mut parts,
            |child, parts| space.mark_leaf(child, parts),
        );
    });
    notify_marked(space, v, value);
}

/// The walk of a direct array: its object children, its string elements (each marked where
/// flat, `mark_flat`), then the weak entries.
fn trace_array<S: TraceSpace, V: MarkVisitor>(space: &S, value: Value, id: RecordId, v: &mut V) {
    if !space.mark_array(id) {
        return;
    }
    let array = space.array(id);
    v.with_parts(|mut parts| {
        Heap::array_children(
            value,
            array,
            space.properties(),
            space.extras(),
            space.elements(),
            |string| mark_flat(space, string),
            parts.work,
            &mut parts.object_roots,
            parts.trace_kind,
            parts.last_proto,
        );
    });
    notify_marked(space, v, value);
}

/// The walk of a direct function: its object children, its closure environment, then the weak
/// entries. The environment edge is the caller's (`MarkVisitor::closure`); its realm edge names a
/// realm other than the main one, which is a root.
fn trace_function<S: TraceSpace, V: MarkVisitor>(space: &S, value: Value, id: RecordId, v: &mut V) {
    if !space.mark_function(id) {
        return;
    }
    let function = space.function(id);
    v.with_parts(|mut parts| object_children_of(space, &mut parts, value, &function.object));
    v.closure(id, function);
    if let Some(realm) = space.function_realm(function) {
        v.with_parts(|parts| parts.work.push(realm));
    }
    notify_marked(space, v, value);
}

/// The object children of `owner` (`Heap::object_children`), into `parts`, none marked as leaves.
fn object_children_of<S: TraceSpace>(
    space: &S,
    parts: &mut VisitParts<'_>,
    owner: Value,
    object: &Object,
) {
    Heap::object_children(
        owner,
        object,
        space.properties(),
        space.extras(),
        space.elements(),
        parts,
        |_, _| false,
    );
}

/// The walk of a direct iterator: its object children, its edges, then the weak entries.
fn trace_iterator<S: TraceSpace, V: MarkVisitor>(space: &S, value: Value, id: RecordId, v: &mut V) {
    if !space.mark_iterator(id) {
        return;
    }
    let iterator = space.iterator(id);
    v.with_parts(|mut parts| {
        object_children_of(space, &mut parts, value, &iterator.object);
        Heap::iterator_edges(iterator, space.iterator_helpers(), space.generators(), parts.work);
    });
    notify_marked(space, v, value);
}

/// The walk of a direct collection: its object children, then its entries.
fn trace_collection<S: TraceSpace, V: MarkVisitor>(space: &S, value: Value, id: RecordId, v: &mut V) {
    if !space.mark_collection(id) {
        return;
    }
    let collection = space.collection(id);
    let arenas = space.collection_arenas();
    v.with_parts(|mut parts| {
        object_children_of(space, &mut parts, value, &collection.object);
        Heap::collection_edges(arenas, collection, parts.work);
    });
    notify_marked(space, v, value);
}

/// The walk of a direct promise: its object children, then its roots.
fn trace_promise<S: TraceSpace, V: MarkVisitor>(space: &S, value: Value, id: RecordId, v: &mut V) {
    if !space.mark_promise(id) {
        return;
    }
    let promise = space.promise(id);
    let rare = space.promise_rare();
    v.with_parts(|mut parts| {
        object_children_of(space, &mut parts, value, &promise.object);
        promise.record.append_roots(rare, parts.work);
    });
    notify_marked(space, v, value);
}

/// The walk of an await state: its roots. An await notifies no weak entry.
fn trace_await<S: TraceSpace, V: MarkVisitor>(space: &S, id: RecordId, v: &mut V) {
    if !space.mark_await(id) {
        return;
    }
    let state = space.await_state(id);
    v.with_parts(|parts| state.extend_roots(parts.work));
}

/// The walk of a direct environment: its children, unless the environment trace takes it
/// whole (`MarkVisitor::environment`).
fn trace_environment<S: TraceSpace, V: MarkVisitor>(space: &S, value: Value, id: RecordId, v: &mut V) {
    let Some(function) = space.environment_record(id).map(|environment| environment.function) else {
        return;
    };
    if v.environment(value, id, function) || !space.mark_environment(id) {
        return;
    }
    let Some(environment) = space.environment_record(id) else {
        return;
    };
    let scope = space.scope_of(environment);
    let runs = space.environment_runs();
    v.with_parts(|parts| {
        Heap::environment_children(environment, scope, runs, parts.work, parts.last_proto);
    });
}

/// The walk of a string: a small string's parts, or a string of parts' held records. The string
/// is marked here, and each part is marked in place when it is flat (`mark_flat`) and pushed
/// onto `work` otherwise, so a string never enters `work` itself: its visit is its parts'.
/// Strings notify no weak entry.
pub(super) fn trace_string<S: TraceSpace>(space: &S, id: RecordId, work: &mut Vec<Value>) {
    if let Some(local) = small_string_local(id) {
        if space.mark_small_string(local) {
            space
                .small_parts(local)
                .for_each_text(|part| mark_part(space, part, work));
        }
    } else if space.mark_string(id) {
        let record = *space.string(id);
        let parts = space.string_parts();
        for_each_held(&parts, &record, |part| mark_part(space, part, work));
    }
}

/// A part a string holds: a flat string is marked where the walk finds it, and any other is
/// pushed onto `work`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn mark_part<S: TraceSpace>(space: &S, part: RecordId, work: &mut Vec<Value>) {
    if !mark_flat(space, part) {
        work.push(Value::direct_string(part));
    }
}

/// Marks the string `id` of an array element or a string part when it is flat, which a leaf
/// visit would skip; answers whether it did. A small string is left to its visit.
pub(super) fn mark_flat<S: TraceSpace>(space: &S, id: RecordId) -> bool {
    if is_small_string(id) {
        return false;
    }
    // An array or a string of parts holds live strings.
    let record = space.string(id);
    let flat = record.is_flat();
    if flat {
        space.mark_string(id);
        // A view's units live in its owner's run, so a live view keeps its owner live.
        if let Some(owner) = record.view_owner() {
            space.mark_string(owner);
        }
    }
    flat
}

/// The walk of a Wasm GC object: the references its payload holds, then the weak entries.
fn trace_wasm_gc<S: TraceSpace, V: MarkVisitor>(space: &S, value: Value, id: RecordId, v: &mut V) {
    if !space.mark_wasm_gc(id) {
        return;
    }
    v.with_parts(|parts| space.wasm_gc(id).trace_children(parts.work));
    notify_marked(space, v, value);
}


impl<R: FnMut(GcTraceKind, Value, quench_edge::ShapeId, bool, &mut Vec<Value>)> MarkVisitor for MarkCtx<'_, '_, R> {
    fn closure(&mut self, _id: RecordId, function: &FunctionRecord) {
        self.environments.closure(function.env, &function.kind(), self.work);
    }

    fn environment(&mut self, value: Value, record_id: RecordId, function: u32) -> bool {
        self.environments.whole(value, record_id, function)
    }

    fn with_parts<T>(&mut self, f: impl FnOnce(VisitParts<'_>) -> T) -> T {
        f(VisitParts {
            work: &mut *self.work,
            object_roots: &mut *self.object_roots,
            trace_kind: self.trace_kind,
            last_proto: &mut self.last_proto,
            shape_roots: None,
        })
    }

    fn weak_entry(&mut self, value: Value, cell: Option<&Cell>, is_marked: &dyn Fn(Value) -> bool) {
        self.ephemerons.newly_marked(value, cell, is_marked, self.work);
    }
}
