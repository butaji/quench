//! Garbage collection: shape compaction.

use super::*;

impl Vm {
    pub(super) fn should_compact_live_shapes(&self, live_shapes: &[u32]) -> bool {
        // Active symbol keys are marked by `append_shape_roots`. A dead symbol
        // can remain in transition history only below its latest Delete;
        // newest-first shape lookup treats that tombstone as absence even if
        // the heap later reuses the symbol's slot for a different symbol.
        let mut reachable = vec![false; self.shapes.len()];
        reachable[0] = true;
        for &object_shape in live_shapes {
            let mut current = Some(object_shape);
            while let Some(id) = current {
                let index = id as usize;
                if reachable[index] {
                    break;
                }
                reachable[index] = true;
                current = self.shapes[index].parent();
            }
        }
        let unreachable = reachable.iter().filter(|live| !**live).count();
        shape_reclaim_threshold_met(self.shapes.len(), unreachable)
    }

    pub(super) fn compact_live_shapes(&mut self, live_shapes: Vec<u32>) {
        // Compiled code and proofs name shapes by id, which compaction renumbers.
        crate::heap::advance_prototype_layout_epoch();
        self.heap.dependencies_mut().retire_cells();
        self.bound_parts_layout.set(None);
        let old_shapes = std::mem::replace(&mut self.shapes, vec![Shape::root()]);
        #[cfg(feature = "profile-memory")]
        let old_shape_count = old_shapes.len();
        #[cfg(feature = "profile-memory")]
        let live_shape_count = live_shapes.len();
        let mut mapping = vec![u32::MAX; old_shapes.len()];
        let mut shapes = Shape::table();
        let mut transitions = super::super::shape_transitions::ShapeTransitionIndex::default();
        let old_accessors = std::mem::take(&mut self.shape_accessors);
        let mut accessors = Vec::new();
        for old_shape in live_shapes {
            let mapping_entry = &mut mapping[old_shape as usize];
            if *mapping_entry == u32::MAX {
                *mapping_entry = rebuild_shape(
                    &old_shapes,
                    &old_accessors,
                    old_shape,
                    &mut shapes,
                    &mut accessors,
                    &mut transitions,
                );
            }
        }
        self.shape_accessors = accessors;
        let layouts = super::super::shape_layouts(&shapes);
        self.heap.remap_live_object_shapes(&mapping, &layouts);
        self.startup_intrinsics.remap_shapes(&mapping);
        self.remap_object_template_shapes(&mapping);
        self.shapes = shapes;
        self.shape_constructors.clear();
        self.transitions = transitions;
        self.shape_slot_memo.clear();
        self.private_site_homes.forget_shapes();
        self.shape_attribute_memo.clear();
        self.plain_copy_shapes.clear();
        self.plain_assign_shapes.clear();
        self.adopted_shapes.clear();
        self.embedding_record_shapes.clear();
        self.function_name_shapes.clear();
        self.object_shapes.reset();
        self.invalidate_field_caches();
        self.holder_hints.clear();
        self.programs.invalidate_shape_bindings();
        self.method_caches.clear_all();
        self.megamorphic_methods.clear();
        self.method_cache_atoms.clear();
        self.method_cache_sites.clear();
        #[cfg(feature = "profile-aggregate")]
        self.remap_invalidated_method_shapes(&mapping);
        #[cfg(feature = "profile-memory")]
        if crate::trace::Channel::Memory.on() {
            eprintln!(
                "{{\"kind\":\"quench-shape-compaction\",\"before\":{},\"after\":{},\"live_shapes\":{}}}",
                old_shape_count,
                self.shapes.len(),
                live_shape_count
            );
        }
    }

    #[cfg(feature = "profile-aggregate")]
    pub(super) fn remap_invalidated_method_shapes(&mut self, mapping: &[u32]) {
        let mut remapped = FxHashMap::default();
        for (mut key, method) in self.invalidated_methods.drain() {
            let Some(shape) = mapping
                .get(key.shape as usize)
                .copied()
                .filter(|shape| *shape != u32::MAX)
            else {
                continue;
            };
            key.shape = shape;
            remapped.insert(key, method);
        }
        self.invalidated_methods = remapped;
    }
}
