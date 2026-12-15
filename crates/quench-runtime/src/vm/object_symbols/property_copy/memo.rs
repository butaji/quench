//! Object symbol-keyed property: the memos of plain copies, the shapes a copy reached and the
//! holds that prove them.

use super::*;
use quench_edge::ShapeId;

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
            .record(shapes.site.target, shapes.site.source, shape);
        if kind == PropertyCopyKind::Set {
            self.record_assign_shape_proof(shapes.site, shape, slots);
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
}
