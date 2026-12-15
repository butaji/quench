//! Object symbol-keyed property: the memos of plain copies, the shapes a copy reached and the
//! holds that prove them.

use super::*;
use quench_edge::ShapeId;
use crate::vm::cache_dependents::HeldCache;

impl Vm {
    /// Records the shape a memoizing plain copy into `target` reached, for the next copy of the
    /// same source shape, in `plain_copy_shapes`, and for a `Set` also in `plain_assign_shapes`
    /// held on the chain.
    pub(super) fn record_plain_copy_memo(
        &mut self,
        target: Value,
        shapes: PlainCopyShapes,
        kind: PropertyCopyKind,
        slots: &EnumerableSlots,
    ) {
        if !shapes.memoizes {
            return;
        }
        let Some(shape) = self.object_data(target).map(Object::shape) else {
            return;
        };
        self.shape
            .plain_copy
            .record(shapes.target_shape, shapes.source_shape, shape);
        // The target is no prototype, so its adds changed no layout of the chain the copy
        // walked, which holds under the hold made now (each link marked a prototype first).
        if kind == PropertyCopyKind::Set {
            let words = self.plain_copy_words_epoch(shapes.source_shape, shape, slots);
            let entry = super::super::super::shape_memo::PlainAssignShape { shape, words };
            if let Some(held) = HeldCache::hold(entry, |dependent| {
                self.hold_chain_to_end(shapes.target_proto, dependent)
            }) {
                self.shape.plain_assign.record(
                    shapes.target_shape,
                    (shapes.source_shape, shapes.target_proto),
                    held,
                );
            }
        }
    }

    /// Records, after `Object.assign` adopted `source`'s shape onto the empty `target` (`before`
    /// is the target's shape, prototype and prototype flag first), the memo the next copy of that
    /// source shape takes (`copy_into_fresh_empty`) rather than walking the chain for each key again:
    /// the adoption proved the chain's keys plain, which holds under the hold made now.
    pub(super) fn memoize_adopted_set_copy(
        &mut self,
        target: Value,
        source: Value,
        before: Option<(quench_edge::ShapeId, Value, bool)>,
    ) {
        if let Some((target_shape, target_proto, false)) = before
            && let Some(shape) = self.object_data(target).map(Object::shape)
            && let Some(slots) = self.shape_enumerable_slots(source)
        {
            let words = self.plain_copy_words_epoch(shape, shape, &slots);
            let entry = super::super::super::shape_memo::PlainAssignShape { shape, words };
            if let Some(held) = HeldCache::hold(entry, |dependent| {
                self.hold_chain_to_end(target_proto, dependent)
            }) {
                self.shape
                    .plain_assign
                    .record(target_shape, (shape, target_proto), held);
            }
        }
    }

    /// Gives the empty `target` the values of `copies` under `shape`, the shape their adds in
    /// order reach (`plain_copy_shapes`).
    pub(super) fn initialize_recorded_copy(
        &mut self,
        target: Value,
        shape: ShapeId,
        copies: &PlainCopies,
    ) {
        let values = copies
            .iter()
            .map(|(_, value, _)| *value)
            .collect::<smallvec::SmallVec<[Value; PLAIN_COPY_INLINE_PROPERTIES]>>();
        self.initialize_plain_copy(target, shape, &values);
    }

    /// Gives an empty `target` the property `values` under `shape`, the shape their adds in
    /// order reach (`plain_copy_shapes`).
    pub(in crate::vm) fn initialize_plain_copy(
        &mut self,
        target: Value,
        shape: ShapeId,
        values: &[Value],
    ) {
        self.heap
            .initialize_object_properties(target, shape, values);
    }

    /// The owner epoch under which the source's `slots`, a shape's whole storage in order, encode as
    /// the words of `shape` (`Heap::slot_encodings_match`); `None` where the slots are not contiguous
    /// or some slot's encoding differs.
    fn plain_copy_words_epoch(
        &self,
        source_shape: ShapeId,
        shape: ShapeId,
        slots: &EnumerableSlots,
    ) -> Option<u64> {
        (slots.contiguous()
            && self
                .heap
                .slot_encodings_match(source_shape, shape, slots.len()))
        .then(|| self.heap.slot_encoding_epoch())
    }
}
