//! One trace walk per record kind. The serial mark and the parallel mark each supply a
//! `MarkVisitor` (what a visit writes to) and a `TraceSpace` (the record marks and readers a
//! visit uses), and `trace_kind` holds the walk of each kind once.

use super::*;
use super::element_arena::ElementRead;
use super::extras_arena::ExtrasRead;

/// The state a visit writes to: the work list and object roots of a child walk, the
/// prototypes pushed last, and the weak map entries a newly marked value may release.
pub(crate) trait MarkVisitor {
    /// Runs `f` on the parts a child walk writes to (`Heap::object_children` and its kin).
    fn with_parts<T>(&mut self, f: impl FnOnce(VisitParts<'_>) -> T) -> T;
    /// Releases the weak map values that wait on `value`, a newly marked value (`cell` is its
    /// legacy cell, when it has one). `is_marked` answers whether a value is marked.
    fn weak_entry(&mut self, value: Value, cell: Option<&Cell>, is_marked: &dyn Fn(Value) -> bool);
}

/// The parts of a visitor a child walk writes to, borrowed apart from one another.
pub(crate) struct VisitParts<'a> {
    pub(crate) work: &'a mut Vec<Value>,
    pub(crate) object_roots: &'a mut dyn FnMut(GcTraceKind, Value, u32, bool, &mut Vec<Value>),
    pub(crate) trace_kind: GcTraceKind,
    pub(crate) last_proto: &'a mut PushedProtos,
}

/// The records a trace walk marks and reads: one mark per family, and the readers the child
/// walks take. The serial heap and the parallel view each implement it.
pub(crate) trait TraceSpace {
    type Extras: ExtrasRead;
    type Elements: ElementRead;
    /// Marks a symbol, answering whether it was newly marked.
    fn mark_symbol(&mut self, id: RecordId) -> bool;
    /// Marks a vector, answering whether it was newly marked.
    fn mark_vector(&mut self, id: RecordId) -> bool;
    /// Marks an iterator, answering whether it was newly marked.
    fn mark_iterator(&mut self, id: RecordId) -> bool;
    /// The record of a marked iterator.
    fn iterator(&self, id: RecordId) -> &IteratorRecord;
    fn properties(&self) -> &ValueArena;
    fn extras(&self) -> &Self::Extras;
    fn elements(&self) -> &Self::Elements;
    fn iterator_helpers(&self) -> &BoxSlab<IteratorHelper>;
    fn generators(&self) -> &BoxSlab<GeneratorRecord>;
    /// Answers whether a value is marked so far.
    fn mark_test(&self) -> impl Fn(Value) -> bool + '_;
}

/// The trace walk of a value of the kind `reference` names, marking it and pushing what it
/// keeps alive onto `v`. Only the kinds walked here are dispatched.
pub(crate) fn trace_kind<S: TraceSpace, V: MarkVisitor>(
    space: &mut S,
    value: Value,
    reference: HeapReference,
    v: &mut V,
) {
    match reference {
        HeapReference::SymbolRecord(id) => {
            if space.mark_symbol(id) {
                notify_marked(space, v, value);
            }
        }
        // A vector holds no heap edges: marking it is the whole walk.
        HeapReference::V128Record(id) => {
            space.mark_vector(id);
        }
        HeapReference::IteratorRecord(id) => trace_iterator(space, value, id, v),
        _ => unreachable!("trace_kind walks only the kinds it is dispatched"),
    }
}

/// A newly marked `value` with no legacy cell: the weak map values that wait on it are told.
fn notify_marked<S: TraceSpace, V: MarkVisitor>(space: &S, v: &mut V, value: Value) {
    let marks = space.mark_test();
    v.weak_entry(value, None, &marks);
}

/// The walk of a direct iterator: its object children, its edges, then the weak entries.
fn trace_iterator<S: TraceSpace, V: MarkVisitor>(space: &mut S, value: Value, id: RecordId, v: &mut V) {
    if !space.mark_iterator(id) {
        return;
    }
    let space = &*space;
    let iterator = space.iterator(id);
    v.with_parts(|mut parts| {
        Heap::object_children(
            value,
            &iterator.object,
            space.properties(),
            space.extras(),
            space.elements(),
            parts.work,
            &mut parts.object_roots,
            parts.trace_kind,
            parts.last_proto,
        );
        Heap::iterator_edges(iterator, space.iterator_helpers(), space.generators(), parts.work);
    });
    notify_marked(space, v, value);
}

impl TraceSpace for Heap {
    type Extras = ExtrasArena;
    type Elements = ElementArena;

    fn mark_symbol(&mut self, id: RecordId) -> bool {
        self.symbol_records.mark(id)
    }

    fn mark_vector(&mut self, id: RecordId) -> bool {
        self.v128_records.mark(id)
    }

    fn mark_iterator(&mut self, id: RecordId) -> bool {
        self.iterator_records.mark(id)
    }

    fn iterator(&self, id: RecordId) -> &IteratorRecord {
        // SAFETY: the caller marked this direct iterator Value, which names an initialized record.
        unsafe { self.iterator_records.get_live(id) }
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

    fn iterator_helpers(&self) -> &BoxSlab<IteratorHelper> {
        &self.iterator_helpers
    }

    fn generators(&self) -> &BoxSlab<GeneratorRecord> {
        &self.generators
    }

    fn mark_test(&self) -> impl Fn(Value) -> bool + '_ {
        let marks = mark_bits!(self);
        move |value| marks.is_marked(value)
    }
}

impl<R: FnMut(GcTraceKind, Value, u32, bool, &mut Vec<Value>)> MarkVisitor for MarkCtx<'_, '_, R> {
    fn with_parts<T>(&mut self, f: impl FnOnce(VisitParts<'_>) -> T) -> T {
        f(VisitParts {
            work: &mut *self.work,
            object_roots: &mut *self.object_roots,
            trace_kind: self.trace_kind,
            last_proto: &mut self.last_proto,
        })
    }

    fn weak_entry(&mut self, value: Value, cell: Option<&Cell>, is_marked: &dyn Fn(Value) -> bool) {
        self.ephemerons.newly_marked(value, cell, is_marked, self.work);
    }
}
