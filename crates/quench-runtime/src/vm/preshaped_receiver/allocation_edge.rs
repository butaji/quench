//! A constructor's allocation edge: once its receivers' storage is learned for the cycle, a
//! construction by the constructor of itself allocates the receiver from the edge's headers
//! alone, held under a dependency on the constructor's own layout and values.
//!
//! Invariant: the edge of learned entry `index` gives exactly the receiver
//! `inline_construct_template` makes for its `new_target` (an empty ordinary object of the
//! constructor's own data `prototype`, in the shape its constructed name gives it), in the
//! storage `reserve_learned_receiver` gives it. That receiver depends on the `prototype`
//! object the constructor's own slot holds, which only a write to the slot or a change of the
//! constructor's layout (a redefined, deleted or accessor `prototype`) can change: marked a
//! prototype, the constructor retires the watch on its exact shape at either
//! (`record_prototype_values`). Its name's shape is a fact of the constructor. Only a constructor
//! without a constant layout (`PreshapedReceiver::len` zero) has an edge, so no field is given
//! at the allocation. A collection forgets every edge, as it may renumber the shapes, free the
//! prototypes the headers name and free the constructor itself; the entry learns it again.
use super::*;
use crate::vm::cache_dependents::{HeldCache, hold_values};

impl Vm {
    /// The receiver of a construction by `constructor` with itself as `new.target`, born from its
    /// learned entry's edge (the module's invariant) once this cycle's sampling is done; `None`,
    /// allocating nothing, where the entry has no live edge or the nursery no room.
    #[inline(always)]
    pub(in crate::vm) fn edge_receiver(&mut self, constructor: Value) -> Option<Value> {
        let index = LearnedReceiver::index(constructor);
        let entry = self.call.learned_receivers[index];
        if entry.new_target != constructor
            || entry.samples < super::super::tier_policy::LEARNED_RECEIVER_SAMPLES
            || !self.call.receiver_edges[index]
                .as_ref()
                .is_some_and(HeldCache::is_held)
        {
            return None;
        }
        let slots = usize::from(entry.slots);
        if slots > INLINE_PROPERTY_COUNT {
            return self.heap.alloc_reserved_receiver(entry.header, slots);
        }
        let template = InlineObjectHeader::of_layout(entry.template);
        Some(
            self.heap
                .alloc_unfilled_object_under_flagged_prototype(template),
        )
    }

    /// Gives learned entry `index` of `constructor` the edge of `this`, the empty receiver its
    /// construction of itself just allocated without a constant layout, where it has none yet
    /// this cycle: its headers and the hold on the constructor (the module's invariant). A
    /// receiver unlike any template, or a full reader table, leaves an empty edge, so the cycle
    /// tries once. The entry as it then is.
    #[cold]
    #[inline(never)]
    pub(super) fn learn_receiver_edge(
        &mut self,
        index: usize,
        constructor: Value,
        this: Value,
    ) -> LearnedReceiver {
        let headers = self.template_headers(this);
        // Marked a prototype, the constructor's writes and layout changes empty the edges on its
        // exact shape, which the mark may have changed (as `Vm::prove_instanceof` holds it).
        if headers.is_some() {
            self.heap.mark_prototype(constructor);
        }
        let held = headers.is_some()
            && self
                .heap
                .object(constructor)
                .is_some_and(|data| {
                    crate::code_dependencies::subscribe_stamps(
                        &[crate::heap::record_prototype_values(data.exact_shape())],
                        &code,
                    )
                });
        match headers.filter(|_| held) {
            Some((template, header)) => {
                let entry = &mut self.call.learned_receivers[index];
                (entry.template, entry.header) = (template, header);
            }
            None => watch.retire(),
        }
        self.call.receiver_edges[index] = Some(edge.unwrap_or_else(HeldCache::empty));
        self.call.learned_receivers[index]
    }

    /// The hold an allocation edge keeps on the values of `constructor`'s exact shape
    /// (`hold_values`); `None` where it has no object or the reader table is full.
    fn hold_receiver_edge(&self, constructor: Value) -> Option<HeldCache<()>> {
        let shape = self.heap.object(constructor)?.exact_shape();
        HeldCache::hold((), |dependent| hold_values(dependent, shape))
    }

    /// The layout of `this` and the header of its receivers over a run, where it is a receiver
    /// template: inline storage, no properties, no extras or exotic access, outside dictionary
    /// storage.
    pub(super) fn template_headers(&mut self, this: Value) -> Option<(u32, InlineObjectHeader)> {
        let data = self.object_data(this)?;
        let (prototype, shape, layout) = (data.proto(), data.shape(), data.layout_id());
        if data.inline_properties(self.heap.extras_arena()).is_none()
            || data.has_extras()
            || data.has_exotic_access()
            || self.shape_is_dictionary(shape)
            || self.shapes[shape.index()].storage_len() != 0
        {
            return None;
        }
        let (extras, elements) = self.heap.arenas_mut();
        let header = InlineObjectHeader::of_run(prototype, shape, extras, elements);
        Some((layout, header))
    }

    /// Forgets every allocation edge: a collection may renumber the shapes and free the
    /// prototypes their headers name.
    pub(super) fn forget_receiver_edges(&mut self) {
        for edge in &mut self.call.receiver_edges {
            *edge = None;
        }
    }
}
