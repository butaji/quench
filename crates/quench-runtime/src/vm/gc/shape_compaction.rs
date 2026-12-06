//! Garbage collection: shape compaction.

use super::*;

impl Vm {
    pub(super) fn should_compact_live_shapes(&self, live_shapes: &[u32]) -> bool {
        // Active symbol keys are marked by `append_shape_roots`. A dead symbol
        // can remain in transition history only below its latest Delete;
        // newest-first shape lookup treats that tombstone as absence even if
        // the heap later reuses the symbol's slot for a different symbol.
        let mut reachable = crate::bitset::BitSet::new(self.shape_state.shapes.len());
        reachable.insert(0);
        for &object_shape in live_shapes {
            let mut current = Some(object_shape);
            while let Some(id) = current {
                let index = id as usize;
                if !reachable.insert(index) {
                    break;
                }
                current = self.shape_state.shapes[index].parent();
            }
        }
        let unreachable = self.shape_state.shapes.len() - reachable.iter().count();
        shape_reclaim_threshold_met(self.shape_state.shapes.len(), unreachable)
    }

    pub(super) fn compact_live_shapes(&mut self, live_shapes: Vec<u32>) {
        // Compiled code and proofs name shapes by id, which compaction renumbers.
        crate::heap::advance_prototype_layout_epoch();
        self.core.heap.dependencies_mut().retire_cells();
        self.atom_state.bound_parts_layout.set(None);
        let old_shapes = std::mem::replace(&mut self.shape_state.shapes, vec![Shape::root()]);
        #[cfg(feature = "profile-memory")]
        let old_shape_count = old_shapes.len();
        #[cfg(feature = "profile-memory")]
        let live_shape_count = live_shapes.len();
        let old_accessors = std::mem::take(&mut self.shape_state.shape_accessors);
        let (mapping, shapes, transitions, accessors) =
            rebuild_live_shapes(&old_shapes, &old_accessors, live_shapes);
        self.shape_state.shape_accessors = accessors;
        let layouts = super::super::shape_layouts(&shapes);
        self.core.heap.remap_live_object_shapes(&mapping, &layouts);
        self.core.startup_intrinsics.remap_shapes(&mapping);
        self.remap_object_template_shapes(&mapping);
        self.shape_state.shapes = shapes;
        self.shape_state.shape_constructors.clear();
        self.shape_state.transitions = transitions;
        self.forget_shape_keyed_caches();
        #[cfg(feature = "profile-aggregate")]
        self.remap_invalidated_method_shapes(&mapping);
        #[cfg(feature = "profile-memory")]
        if crate::trace::Channel::Memory.on() {
            eprintln!(
                "{{\"kind\":\"quench-shape-compaction\",\"before\":{},\"after\":{},\"live_shapes\":{}}}",
                old_shape_count,
                self.shape_state.shapes.len(),
                live_shape_count
            );
        }
    }

    /// Clears the caches keyed by shape ids, which compaction renumbered.
    fn forget_shape_keyed_caches(&mut self) {
        self.shape_state.shape_slot_memo.clear();
        self.shape_proofs.private_site_homes.forget_shapes();
        self.shape_state.shape_attribute_memo.clear();
        self.shape_state.plain_copy_shapes.clear();
        self.shape_state.plain_assign_shapes.clear();
        self.shape_state.adopted_shapes.clear();
        self.shape_state.embedding_record_shapes.clear();
        self.shape_state.function_name_shapes.clear();
        self.shape_state.object_shapes.reset();
        self.invalidate_field_caches();
        self.field_state.holder_hints.clear();
        self.program_state.programs.invalidate_shape_bindings();
        self.field_state.method_caches.clear_all();
        self.field_state.megamorphic_methods.clear();
        self.field_state.method_cache_atoms.clear();
        self.field_state.method_cache_sites.clear();
    }

    #[cfg(feature = "profile-aggregate")]
    pub(super) fn remap_invalidated_method_shapes(&mut self, mapping: &[u32]) {
        let mut remapped = FxHashMap::default();
        for (mut key, method) in self.field_state.invalidated_methods.drain() {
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
        self.field_state.invalidated_methods = remapped;
    }
}

/// The live shapes of `old_shapes` rebuilt into a fresh table, each once: the old-to-new shape
/// mapping, the new table, its transitions and its accessor functions.
fn rebuild_live_shapes(
    old_shapes: &[Shape],
    old_accessors: &[ShapeAccessors],
    live_shapes: Vec<u32>,
) -> (
    Vec<u32>,
    Vec<Shape>,
    super::super::shape_transitions::ShapeTransitionIndex,
    Vec<ShapeAccessors>,
) {
    let mut mapping = vec![u32::MAX; old_shapes.len()];
    let mut shapes = Shape::table();
    let mut transitions = super::super::shape_transitions::ShapeTransitionIndex::default();
    let mut accessors = Vec::new();
    for old_shape in live_shapes {
        let mapping_entry = &mut mapping[old_shape as usize];
        if *mapping_entry == u32::MAX {
            *mapping_entry = rebuild_shape(
                old_shapes,
                old_accessors,
                old_shape,
                &mut shapes,
                &mut accessors,
                &mut transitions,
            );
        }
    }
    (mapping, shapes, transitions, accessors)
}

pub(super) fn append_compacted_shape(
    shapes: &mut Vec<Shape>,
    transitions: &mut super::super::shape_transitions::ShapeTransitionIndex,
    parent: u32,
    transition: ShapeTransition,
    storage_len: usize,
) -> u32 {
    let cache_key = transition.cache_key();
    if let Some(key) = cache_key
        && let Some(shape) = transitions.get(shapes, parent, key)
    {
        return shape;
    }
    let shape = u32::try_from(shapes.len()).expect("object shape table exhausted");
    let dictionary_trigger = match transition {
        ShapeTransition::Dictionary { trigger } => Some(trigger),
        _ => shapes[parent as usize].dictionary_trigger(),
    };
    let parent_facts = shapes[parent as usize].facts;
    push_child(
        shapes,
        Shape::child(
            Some(parent),
            transition,
            storage_len,
            dictionary_trigger,
            parent_facts,
        ),
    );
    if let Some(key) = cache_key {
        transitions.insert(shapes, parent, key, shape);
    }
    shape
}

/// Rebuilds `old_shape`'s live chain into `shapes`, recording its accessor functions anew in
/// `accessors`, so compaction drops the dead shapes' accessors too.
pub(super) fn rebuild_shape(
    old_shapes: &[Shape],
    old_accessors: &[ShapeAccessors],
    old_shape: u32,
    shapes: &mut Vec<Shape>,
    accessors: &mut Vec<ShapeAccessors>,
    transitions: &mut super::super::shape_transitions::ShapeTransitionIndex,
) -> u32 {
    let mut parent = 0;
    for transition in provenance::metadata_transitions(old_shapes, old_shape) {
        parent = append_compacted_shape(shapes, transitions, parent, transition, 0);
    }
    if let Some(shape) = shape_lookup::rebuild_owned_dictionary(
        old_shapes,
        old_accessors,
        old_shape,
        shapes,
        accessors,
        parent,
    ) {
        return shape;
    }
    let old_slots = active_shape_attributes(old_shapes, old_shape);
    for slot in old_slots.into_iter().enumerate() {
        parent = append_compacted_slot(shapes, transitions, parent, old_accessors, accessors, slot);
    }
    if let Some(trigger) = old_shapes[old_shape as usize].dictionary_trigger() {
        parent = append_compacted_shape(
            shapes,
            transitions,
            parent,
            ShapeTransition::Dictionary { trigger },
            old_shapes[old_shape as usize].storage_len(),
        );
    }
    parent
}

/// Appends one of an old shape's slots: its add, or a vacancy, then for an accessor a
/// descriptor after it. A data slot's attributes ride on the add.
fn append_compacted_slot(
    shapes: &mut Vec<Shape>,
    transitions: &mut super::super::shape_transitions::ShapeTransitionIndex,
    parent: u32,
    old_accessors: &[ShapeAccessors],
    accessors: &mut Vec<ShapeAccessors>,
    (slot, entry): (usize, Option<(property_key::PropertyKey, ShapeAttributes)>),
) -> u32 {
    let slot = u32::try_from(slot).expect("object property index exceeds u32");
    let storage_len = slot as usize + 1;
    let data = entry.and_then(|(_, attributes)| attributes.data());
    let transition = match entry {
        Some((key, _)) => ShapeTransition::Add {
            key,
            slot,
            attributes: data.unwrap_or(DEFAULT_DATA_ATTRIBUTES),
        },
        None => ShapeTransition::Vacant,
    };
    let mut parent = append_compacted_shape(shapes, transitions, parent, transition, storage_len);
    if let Some((_, attributes)) = entry
        && data.is_none()
    {
        let attributes = attributes.rehomed(old_accessors, accessors);
        parent = append_compacted_shape(
            shapes,
            transitions,
            parent,
            ShapeTransition::Descriptor { slot, attributes },
            storage_len,
        );
    }
    parent
}
