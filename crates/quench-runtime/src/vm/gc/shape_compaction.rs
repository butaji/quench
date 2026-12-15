//! Garbage collection: shape compaction.


use super::*;
use quench_edge::{ShapeId, ShapeMint};

impl Vm {
    pub(super) fn should_compact_live_shapes(&self, live_shapes: &[ShapeId]) -> bool {
        // Active symbol keys are marked by `append_shape_roots`. A dead symbol
        // can remain in transition history only below its latest Delete;
        // newest-first shape lookup treats that tombstone as absence even if
        // the heap later reuses the symbol's slot for a different symbol.
        let mut reachable = crate::bitset::BitSet::new(self.shapes.len());
        reachable.insert(0);
        for &object_shape in live_shapes {
            let mut current = Some(object_shape);
            while let Some(id) = current {
                if !reachable.insert(id.index()) {
                    break;
                }
                current = self.shapes[id.index()].parent();
            }
        }
        let unreachable = self.shapes.len() - reachable.iter().count();
        shape_reclaim_threshold_met(self.shapes.len(), unreachable)
    }

    pub(super) fn compact_live_shapes(&mut self, live_shapes: Vec<ShapeId>) {
        // Compiled code and proofs name shapes by id, which compaction renumbers.
        crate::heap::advance_prototype_layout_epoch();
        self.heap.dependencies_mut().retire_layouts();
        self.shape.bound_parts_layout.set(None);
        let old_shapes = std::mem::replace(&mut self.shapes, vec![Shape::root()]);
        let old_accessors = std::mem::take(&mut self.shape.accessors);
        let (mapping, shapes, ids, transitions, accessors) =
            rebuild_live_shapes(&old_shapes, &old_accessors, live_shapes);
        self.shape.accessors = accessors;
        let layouts = super::super::shape_layouts(&shapes);
        self.heap.remap_live_object_shapes(&mapping, &layouts);
        self.startup_intrinsics.remap_shapes(&mapping);
        self.shapes = shapes;
        self.shape_ids = ids;
        self.shape.constructors.clear();
        self.shape.transitions = transitions;
        self.forget_shape_keyed_caches();
    }

    /// Clears the caches keyed by shape ids, which compaction renumbered.
    fn forget_shape_keyed_caches(&mut self) {
        self.shape.slot_memo.clear();
        self.private.site_homes.forget_shapes();
        self.shape.attribute_memo.clear();
        self.shape.plain_copy.clear();
        self.shape.plain_assign.clear();
        self.shape.embedding_record.clear();
        self.shape.function_name.clear();
        self.shape.object.reset();
        self.retire_dependency(crate::vm::specializations::SHAPE_TABLE);
        // Shape ids are renumbered, so the add sets, keyed adds, accessor and inherited entries and chains naming them go: the
        // only wholesale clear of them, which the retirement above does not make (its dependents empty single entries).
        self.field.clear_fact_entries();
        self.field.holder_hints.clear();
        self.programs.invalidate_shape_bindings();
    }
}

/// The live shapes of `old_shapes` rebuilt into a fresh table, each once: the old-to-new shape
/// mapping, the new table and its mint, its transitions and its accessor functions.
fn rebuild_live_shapes(
    old_shapes: &[Shape],
    old_accessors: &[ShapeAccessors],
    live_shapes: Vec<ShapeId>,
) -> (
    Vec<Option<ShapeId>>,
    Vec<Shape>,
    ShapeMint,
    super::super::shape_transitions::ShapeTransitionIndex,
    Vec<ShapeAccessors>,
) {
    let mut mapping = vec![None; old_shapes.len()];
    let (mut shapes, mut ids) = Shape::table_and_ids();
    let mut transitions = super::super::shape_transitions::ShapeTransitionIndex::default();
    let mut accessors = Vec::new();
    for old_shape in live_shapes {
        if mapping[old_shape.index()].is_none() {
            mapping[old_shape.index()] = Some(rebuild_shape(
                old_shapes,
                old_accessors,
                old_shape,
                &mut shapes,
                &mut ids,
                &mut accessors,
                &mut transitions,
            ));
        }
    }
    (mapping, shapes, ids, transitions, accessors)
}

pub(super) fn append_compacted_shape(
    shapes: &mut Vec<Shape>,
    ids: &mut ShapeMint,
    transitions: &mut super::super::shape_transitions::ShapeTransitionIndex,
    parent: ShapeId,
    transition: ShapeTransition,
    storage_len: usize,
) -> ShapeId {
    let cache_key = transition.cache_key();
    if let Some(key) = cache_key
        && let Some(shape) = transitions.get(shapes, parent, key)
    {
        return shape;
    }
    let shape = ids.mint();
    let dictionary_trigger = match transition {
        ShapeTransition::Dictionary { trigger } => Some(trigger),
        _ => shapes[parent.index()].dictionary_trigger(),
    };
    let parent_facts = shapes[parent.index()].facts;
    transitions.append(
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
    old_shape: ShapeId,
    shapes: &mut Vec<Shape>,
    ids: &mut ShapeMint,
    accessors: &mut Vec<ShapeAccessors>,
    transitions: &mut super::super::shape_transitions::ShapeTransitionIndex,
) -> ShapeId {
    let mut parent = ROOT_SHAPE;
    for transition in provenance::metadata_transitions(old_shapes, old_shape) {
        parent = append_compacted_shape(shapes, ids, transitions, parent, transition, 0);
    }
    if let Some(shape) = shape_lookup::rebuild_owned_dictionary(
        old_shapes,
        old_accessors,
        old_shape,
        shapes,
        ids,
        accessors,
        parent,
    ) {
        return shape;
    }
    append_compacted_slots(
        old_shapes,
        old_accessors,
        old_shape,
        shapes,
        ids,
        accessors,
        transitions,
        parent,
    )
}

/// Appends `old_shape`'s slots after `parent`, in order, then its dictionary trigger when it has
/// one: the shape they end at.
fn append_compacted_slots(
    old_shapes: &[Shape],
    old_accessors: &[ShapeAccessors],
    old_shape: ShapeId,
    shapes: &mut Vec<Shape>,
    ids: &mut ShapeMint,
    accessors: &mut Vec<ShapeAccessors>,
    transitions: &mut super::super::shape_transitions::ShapeTransitionIndex,
    mut parent: ShapeId,
) -> ShapeId {
    let old_slots = active_shape_attributes(old_shapes, old_shape);
    for slot in old_slots.into_iter().enumerate() {
        parent = append_compacted_slot(
            shapes,
            ids,
            transitions,
            parent,
            old_accessors,
            accessors,
            slot,
        );
    }
    if let Some(trigger) = old_shapes[old_shape.index()].dictionary_trigger() {
        parent = append_compacted_shape(
            shapes,
            ids,
            transitions,
            parent,
            ShapeTransition::Dictionary { trigger },
            old_shapes[old_shape.index()].storage_len(),
        );
    }
    parent
}

/// Appends one of an old shape's slots: its add, or a vacancy, then for an accessor a
/// descriptor after it. A data slot's attributes ride on the add.
fn append_compacted_slot(
    shapes: &mut Vec<Shape>,
    ids: &mut ShapeMint,
    transitions: &mut super::super::shape_transitions::ShapeTransitionIndex,
    parent: ShapeId,
    old_accessors: &[ShapeAccessors],
    accessors: &mut Vec<ShapeAccessors>,
    (slot, entry): (usize, Option<(property_key::PropertyKey, ShapeAttributes)>),
) -> ShapeId {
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
    let mut parent =
        append_compacted_shape(shapes, ids, transitions, parent, transition, storage_len);
    if let Some((_, attributes)) = entry
        && data.is_none()
    {
        let attributes = attributes.rehomed(old_accessors, accessors);
        parent = append_compacted_shape(
            shapes,
            ids,
            transitions,
            parent,
            ShapeTransition::Descriptor { slot, attributes },
            storage_len,
        );
    }
    parent
}
