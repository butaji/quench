//! Object symbol-keyed property: the memos of plain copies, the shapes a copy reached and the
//! cells that prove them.

use super::*;

impl Vm {
    /// Records the shape a memoizing plain copy into `target` reached, for the next copy of the
    /// same source shape, in `plain_copy_shapes`, and for a `Set` also in `plain_assign_shapes`
    /// under the chain's cell.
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
        self.shape_state
            .plain_copy_shapes
            .record(shapes.target_shape, shapes.source_shape, shape);
        // The target is no prototype, so its adds changed no layout of the chain the copy
        // walked, which holds under the cell made now (each link marked a prototype first).
        if kind == PropertyCopyKind::Set
            && let Some(cell) = self.chain_cell_to_end(shapes.target_proto)
        {
            let words = self.plain_copy_words_epoch(shapes.source_shape, shape, slots);
            let entry = super::super::super::shape_memo::PlainAssignShape { shape, cell, words };
            self.shape_state.plain_assign_shapes.record(
                shapes.target_shape,
                (shapes.source_shape, shapes.target_proto),
                entry,
            );
        }
    }

    /// Records, after `Object.assign` adopted `source`'s shape onto the empty `target` (`before`
    /// is the target's shape, prototype and prototype flag first), the memo the next copy of that
    /// source shape takes (`copy_into_fresh_empty`) rather than walking the chain for each key again:
    /// the adoption proved the chain's keys plain, which holds under the cell made now.
    pub(super) fn memoize_adopted_set_copy(
        &mut self,
        target: Value,
        source: Value,
        before: Option<(u32, Value, bool)>,
    ) {
        if let Some((target_shape, target_proto, false)) = before
            && let Some(shape) = self.object_data(target).map(Object::shape)
            && let Some(slots) = self.shape_enumerable_slots(source)
            && let Some(cell) = self.chain_cell_to_end(target_proto)
        {
            let words = self.plain_copy_words_epoch(shape, shape, &slots);
            let entry = super::super::super::shape_memo::PlainAssignShape { shape, cell, words };
            self.shape_state
                .plain_assign_shapes
                .record(target_shape, (shape, target_proto), entry);
        }
    }

    /// Gives the empty `target` the values of `copies` under `shape`, the shape their adds in
    /// order reach (`plain_copy_shapes`).
    pub(super) fn initialize_recorded_copy(
        &mut self,
        target: Value,
        shape: u32,
        copies: &PlainCopies,
    ) {
        let values = copies
            .iter()
            .map(|(_, value, _)| *value)
            .collect::<smallvec::SmallVec<[Value; PLAIN_COPY_INLINE_PROPERTIES]>>();
        self.initialize_plain_copy(
            target,
            shape,
            &values,
            copies.iter().map(|(atom, _, _)| *atom),
        );
    }

    /// Gives an empty `target` the properties `values` of `atoms` under `shape`, the shape their
    /// adds in order reach (`plain_copy_shapes`).
    pub(in crate::vm) fn initialize_plain_copy(
        &mut self,
        target: Value,
        shape: u32,
        values: &[Value],
        atoms: impl Iterator<Item = Atom>,
    ) {
        self.core
            .heap
            .initialize_object_properties(target, shape, values);
        self.note_plain_copy_atoms(target, atoms);
    }

    /// Invalidates the method caches that a plain copy's adds of `atoms` to `target` may name.
    pub(in crate::vm) fn note_plain_copy_atoms(
        &mut self,
        target: Value,
        atoms: impl Iterator<Item = Atom>,
    ) {
        for atom in atoms {
            if self.method_caches_may_name(atom) {
                self.invalidate_method_caches_for_prototype_add(target, atom);
            }
        }
    }

    /// The owner epoch under which the source's `slots`, a shape's whole storage in order, encode as
    /// the words of `shape` (`Heap::slot_encodings_match`); `None` where the slots are not contiguous
    /// or some slot's encoding differs.
    fn plain_copy_words_epoch(
        &self,
        source_shape: u32,
        shape: u32,
        slots: &EnumerableSlots,
    ) -> Option<u64> {
        (slots.contiguous()
            && self
                .heap
                .slot_encodings_match(source_shape, shape, slots.len()))
        .then(|| self.core.heap.slot_encoding_epoch())
    }
}
