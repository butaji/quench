//! The visit of one value by a parallel marker: the kinds it marks inline (objects, arrays,
//! functions and strings), and the state a visit writes to (`Visit`).

use super::*;
use crate::heap::{small_strings, string_parts};

/// What one value's visit writes to: the worklist, the batch the collector applies, the object
/// roots' trace, and the prototypes already pushed by this round.
pub(super) struct Visit<'a> {
    pub(super) work: &'a mut Vec<Value>,
    pub(super) batch: &'a mut ParallelMarkBatch,
    pub(super) object_roots: Option<&'a ParallelObjectRootTrace<'a>>,
    pub(super) trace_kind: GcTraceKind,
    pub(super) last_proto: &'a mut PushedProtos,
}

impl Visit<'_> {
    /// `Heap::object_children` of `object`, owned by `owner`, into this visit's state.
    pub(super) fn object_children(
        &mut self,
        owner: Value,
        object: &Object,
        properties: &ValueArena,
    ) {
        Heap::object_children(
            owner,
            object,
            properties,
            self.work,
            &mut object_roots_sink(self.object_roots, &mut self.batch.object_roots),
            self.trace_kind,
            self.last_proto,
        );
    }
}

/// Where a visit's object roots go: appended to the round's shared trace when it has one, else
/// deferred to the collector in `deferred` (`ParallelMarkBatch::object_roots`).
pub(super) fn object_roots_sink<'a>(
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

impl<'heap> ParallelMarkView<'heap> {
    /// `Heap::mark_value` on a worker: marks `value` if new and pushes what it keeps alive,
    /// leaving to the batch what the collector must apply (see the module documentation). Objects,
    /// arrays, functions and strings are visited here; the rarer kinds by `mark_rare_value`.
    #[inline]
    pub(super) fn mark_value(&self, value: Value, visit: &mut Visit<'_>) {
        let Some(reference) = value.heap_reference() else {
            return;
        };
        let kind = match reference {
            HeapReference::ObjectRecord(id) => self.mark_object(value, id, visit),
            HeapReference::ArrayRecord(id) => self.mark_array(value, id, visit),
            HeapReference::FunctionRecord(id) => self.mark_function(value, id, visit),
            HeapReference::StringRecord(id) => self.mark_string(id, visit.work),
            _ => {
                self.mark_rare_value(value, reference, visit);
                return;
            }
        };
        if let Some(kind) = kind {
            visit.batch.count_marked(kind);
        }
    }

    /// The object kind of `mark_value`: marked if new, with its children and roots.
    fn mark_object(&self, value: Value, id: RecordId, visit: &mut Visit<'_>) -> Option<CellKind> {
        if !self.objects.mark_if_new(id) {
            return None;
        }
        // SAFETY: this view just marked the occupied record.
        let object = unsafe { self.objects.get(id) };
        let (strings, small_strings) = (self.strings, self.small_strings);
        let (roots, trace_kind) = (visit.object_roots, visit.trace_kind);
        {
            let mut object_roots = object_roots_sink(roots, &mut visit.batch.object_roots);
            Heap::object_children_marking(
                value,
                object,
                self.properties,
                |child, work, last_proto| match child.heap_reference() {
                    Some(HeapReference::StringRecord(string)) => {
                        string_parts::mark_leaf_string_if_new(
                            &strings,
                            &small_strings,
                            string,
                            work,
                        )
                    }
                    Some(HeapReference::ArrayRecord(array)) => self
                        .mark_leaf_array_if_new(child, array, roots, trace_kind, last_proto, work),
                    _ => false,
                },
                visit.work,
                &mut object_roots,
                trace_kind,
                visit.last_proto,
            );
        }
        self.note_marked_key(value, visit.batch);
        Some(CellKind::Object)
    }

    /// The array kind of `mark_value`: marked if new, with its children, sparse elements and
    /// roots.
    fn mark_array(&self, value: Value, id: RecordId, visit: &mut Visit<'_>) -> Option<CellKind> {
        if !self.arrays.mark_if_new(id) {
            return None;
        }
        // SAFETY: this view just marked the occupied record.
        let array = unsafe { self.arrays.get(id) };
        let strings = self.strings;
        {
            let mut object_roots =
                object_roots_sink(visit.object_roots, &mut visit.batch.object_roots);
            Heap::array_children(
                value,
                array,
                self.properties,
                |string| string_parts::mark_flat_if_new(&strings, string),
                visit.work,
                &mut object_roots,
                visit.trace_kind,
                visit.last_proto,
            );
        }
        self.sparse_elements(value, visit.work);
        self.note_marked_key(value, visit.batch);
        Some(CellKind::Array)
    }

    /// The function kind of `mark_value`: marked if new, with its children, and its closure
    /// environment followed by the round or by the collector.
    fn mark_function(&self, value: Value, id: RecordId, visit: &mut Visit<'_>) -> Option<CellKind> {
        if !self.functions.mark_if_new(id) {
            return None;
        }
        // SAFETY: this view just marked the occupied record.
        let function = unsafe { self.functions.get(id) };
        {
            let mut object_roots =
                object_roots_sink(visit.object_roots, &mut visit.batch.object_roots);
            Heap::function_children(
                value,
                function,
                self.properties,
                visit.work,
                &mut object_roots,
                visit.trace_kind,
                visit.last_proto,
            );
        }
        if self.reads_closures {
            visit.batch.closures.push(id);
        } else {
            visit.work.push(function.env);
        }
        self.note_marked_key(value, visit.batch);
        Some(CellKind::Function)
    }

    /// The string kind of `mark_value`. A string holds no edges but its parts': marking it and
    /// tracing them is the visit.
    fn mark_string(&self, id: RecordId, work: &mut Vec<Value>) -> Option<CellKind> {
        if let Some(local) = small_strings::small_string_local(id) {
            if !self.small_strings.mark_if_new(local) {
                return None;
            }
            small_strings::trace_small_if_new(&self.small_strings, &self.strings, local, work);
        } else {
            if !self.strings.mark_if_new(id) {
                return None;
            }
            string_parts::trace_parts_if_new(&self.strings, id, work);
        }
        Some(CellKind::String)
    }
}
