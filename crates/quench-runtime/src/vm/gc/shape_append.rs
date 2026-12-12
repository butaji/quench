//! The mark callback's visit of one object's shape (`ParallelShapeTrace::append`).

use super::*;

impl ParallelShapeTrace<'_> {
    // Called once per marked object: a shape already seen with no owned roots to add is the
    // common visit, answered by two loads here; the rest is out of line.
    #[inline(always)]
    pub(super) fn append(
        &self,
        trace_kind: GcTraceKind,
        owner: Value,
        shape: u32,
        flags: ObjectTraceFlags,
        roots: &mut Vec<Value>,
    ) {
        let (word, mask) = (
            shape as usize / u64::BITS as usize,
            1_u64 << (shape % u64::BITS),
        );
        if !flags.is_prototype()
            && !(flags.has_meta_descriptor() && !self.side_descriptors.is_empty())
            && trace_kind != GcTraceKind::VerifyFull
            && self.owned_roots.is_empty()
            && self.marked_constructor_shapes[word].load(Ordering::Relaxed) & mask != 0
        {
            return;
        }
        self.append_visit(trace_kind, owner, shape, flags, roots);
    }

    #[inline(never)]
    fn append_visit(
        &self,
        trace_kind: GcTraceKind,
        owner: Value,
        shape: u32,
        flags: ObjectTraceFlags,
        roots: &mut Vec<Value>,
    ) {
        // The constructor bit follows the shape bit for every shape: set, a non-prototype
        // holder has nothing to add, so a shape already seen costs one load.
        let (word, mask) = (
            shape as usize / u64::BITS as usize,
            1_u64 << (shape % u64::BITS),
        );
        if flags.is_prototype()
            || trace_kind == GcTraceKind::VerifyFull
            || self.marked_constructor_shapes[word].load(Ordering::Relaxed) & mask == 0
        {
            self.append_shape_edges(trace_kind, shape, flags.is_prototype(), roots);
        }
        self.push_owner_roots(owner, flags, roots);
    }

    #[inline]
    fn push_owner_roots(&self, owner: Value, flags: ObjectTraceFlags, roots: &mut Vec<Value>) {
        if !self.owned_roots.is_empty()
            && self.owned_root_filter.may_hold(owner)
            && let Some(edges) = self.owned_roots.get(&owner)
        {
            roots.extend(edges.iter().copied());
        }
        self.push_meta_descriptor_roots(owner, flags, roots);
    }

    #[inline]
    fn push_meta_descriptor_roots(
        &self,
        owner: Value,
        flags: ObjectTraceFlags,
        roots: &mut Vec<Value>,
    ) {
        if flags.has_meta_descriptor()
            && !self.side_descriptors.is_empty()
            && let Some(&descriptor) = self.side_descriptors.get(&owner)
            && descriptor.heap_index().is_some()
        {
            roots.push(descriptor);
        }
        if flags.is_prototype()
            && !self.proto_default_descriptors.is_empty()
            && let Some(&descriptor) = self.proto_default_descriptors.get(&owner)
            && descriptor.heap_index().is_some()
        {
            roots.push(descriptor);
        }
    }
}
