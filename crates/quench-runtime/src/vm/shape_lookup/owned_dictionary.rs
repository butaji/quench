//! Owned dictionaries: the shape of the one object that entered dictionary mode by deleting
//! most of its properties (`DictionaryTrigger::DeletionPattern`). No cache or other object
//! names it, so its lookup index is the authority, which each add moves to the next shape
//! outside the transition cache. Its first `SHAPE_MAKING_EDITS` deletes and descriptor edits
//! do so too, so a shape that settled after a few deletes (a global object) never changes and
//! keeps its by-name hints; later ones edit the shape in place, and an object used as a map
//! makes no shape per delete and offers no hint (`Vm::owned_shape_edits_in_place`).
use quench_rows::ShapeId;

use super::*;
use crate::snapshot::{SnapshotError, SnapshotResult};
use quench_edge::ShapeId;

/// The deletes and descriptor edits of an owned dictionary that make a shape of their own.
const SHAPE_MAKING_EDITS: u8 = 8;

/// The deletes a layout's chain shares before its next delete makes the object its own
/// dictionary (`DictionaryTrigger::DeletionPattern`), unless most slots are vacated first. A
/// constructor that replaces a few of its fields, as `makeObservable` deletes each observable
/// data field to define its accessor, makes the same transitions for every instance, which
/// the transition cache shares and the field caches cover; an object used as a map passes
/// the bound within a few deletes and edits a dictionary of its own.
const SHARED_DELETIONS: usize = 8;

/// One slot's live property and attributes (`ShapeLookupIndex::slot_entries`).
type SlotEntry = Option<(PropertyKey, ShapeAttributes)>;

pub(in crate::vm) fn is_owned(shape: &Shape) -> bool {
    shape.dictionary_trigger() == Some(DictionaryTrigger::DeletionPattern)
}

/// Whether more of `storage_len` slots are vacated than hold the `live` properties: when an
/// object enters dictionary mode by deleting, and when an owned dictionary packs its storage.
fn mostly_vacated(storage_len: usize, live: usize) -> bool {
    storage_len - live > live
}

/// `facts` with those the attributes of `slots` introduce.
fn facts_with(facts: ShapeFacts, slots: &[SlotEntry]) -> ShapeFacts {
    let live = slots
        .iter()
        .enumerate()
        .filter_map(|(slot, entry)| Some((slot as u32, entry.as_ref()?.1)));
    live.fold(facts, |facts, (slot, attributes)| {
        facts.extended_by(ShapeTransition::Descriptor { slot, attributes })
    })
}

/// The owned dictionary after `parent` of `storage_len` slots, which `index` holds: one shape
/// however many there are, as its index, not its chain, holds them.
fn owned_dictionary_shape(
    parent: ShapeId,
    facts: ShapeFacts,
    storage_len: usize,
    index: Box<ShapeLookupIndex>,
) -> Shape {
    let trigger = DictionaryTrigger::DeletionPattern;
    let mut shape = Shape::child(
        Some(parent),
        ShapeTransition::Dictionary { trigger },
        storage_len,
        Some(trigger),
        facts,
    );
    shape.lookup_index = OnceCell::from(index);
    shape
}

/// The slots of owned dictionary `shape` from its index, which holds what its chain does not.
/// Read by collections, which only read initialized indexes.
pub(in crate::vm) fn owned_slots(shapes: &[Shape], shape: ShapeId) -> Option<Vec<SlotEntry>> {
    let entry = &shapes[shape.index()];
    is_owned(entry)
        .then(|| entry.lookup_index.get())
        .flatten()
        .map(|index| index.slot_entries(entry.storage_len()))
}

/// Owned dictionary `old_shape` rebuilt after `parent` by a shape compaction: one shape however
/// wide it is, its accessors rehomed, where a chain rebuild made one per slot.
pub(in crate::vm) fn rebuild_owned_dictionary(
    old_shapes: &[Shape],
    old_accessors: &[ShapeAccessors],
    old_shape: ShapeId,
    shapes: &mut Vec<Shape>,
    ids: &mut ShapeMint,
    accessors: &mut Vec<ShapeAccessors>,
    parent: ShapeId,
) -> Option<ShapeId> {
    let slots: Vec<SlotEntry> = (owned_slots(old_shapes, old_shape)?.into_iter())
        .map(|entry| {
            entry.map(|(key, attributes)| (key, attributes.rehomed(old_accessors, accessors)))
        })
        .collect();
    let (facts, index) = (
        facts_with(shapes[parent.index()].facts, &slots),
        Box::new(ShapeLookupIndex::from_slots(&slots)),
    );
    let id = ids.mint();
    shapes.push(owned_dictionary_shape(parent, facts, slots.len(), index));
    Some(id)
}

/// Every owned dictionary's slots, for a snapshot.
pub(in crate::vm) fn owned_dictionaries(shapes: &[Shape]) -> Vec<(ShapeId, Vec<SlotEntry>)> {
    // The table's entries are its ids: each index is the dense id the table minted it.
    (0..shapes.len())
        .map(|index| ShapeId::from_raw(index as u32))
        .filter_map(|id| Some((id, owned_slots(shapes, id)?)))
        .collect()
}

/// Restores the indexes `owned_dictionaries` wrote, with the facts their in-place
/// descriptors introduced.
pub(in crate::vm) fn restore_owned_dictionaries(
    shapes: &mut [Shape],
    owned: Vec<(ShapeId, Vec<SlotEntry>)>,
) -> SnapshotResult<()> {
    for (id, slots) in owned {
        let shape = shapes
            .get_mut(id.index())
            .ok_or_else(|| SnapshotError("snapshot dictionary names no shape".into()))?;
        shape.facts = facts_with(shape.facts, &slots);
        shape.lookup_index = OnceCell::from(Box::new(ShapeLookupIndex::from_slots(&slots)));
    }
    Ok(())
}

impl Vm {
    /// `transition` applied to owned dictionary `shape`, or `None` when `shape` is not one or
    /// `transition` is metadata, which provenance reads from the chain. An add, which lengthens
    /// the storage its shape id records (`ValueArena::len`), makes the next shape, which takes
    /// the index; so do the first `SHAPE_MAKING_EDITS` deletes and descriptor edits, and the one
    /// after them makes the last shape, which later edits change in place. None enters the
    /// transition cache, and the index is never derived again: an object used as a map
    /// otherwise cached and indexed a shape per add and delete, which each collection dropped
    /// and the next round made again.
    pub(in crate::vm) fn owned_dictionary_edit(
        &mut self,
        shape: ShapeId,
        transition: ShapeTransition,
    ) -> Option<ShapeId> {
        if !is_owned(&self.shapes[shape.index()]) {
            return None;
        }
        let added = match transition {
            ShapeTransition::Add { .. } => 1,
            ShapeTransition::Delete { .. } | ShapeTransition::Descriptor { .. } => 0,
            _ => return None,
        };
        if self.shapes[shape.index()].lookup_index.get().is_none() {
            let index = Box::new(derive_shape_lookup_index(&self.shapes, shape));
            self.shapes[shape.index()].lookup_index = OnceCell::from(index);
        }
        if added == 0 {
            let index = self.shapes[shape.index()]
                .lookup_index
                .get_mut()
                .expect("an owned dictionary has its index");
            if index.edits > SHAPE_MAKING_EDITS {
                return Some(self.edit_owned_in_place(shape, transition));
            }
            index.edits += 1;
        }
        let storage_len = self.shapes[shape.index()].storage_len() + added;
        Some(self.append_shape(shape, transition, storage_len))
    }

    /// `transition` applied to owned dictionary `shape` in place: its index and facts change,
    /// and it stays `shape`, which offers no hint (`owned_shape_edits_in_place`).
    fn edit_owned_in_place(&mut self, shape: ShapeId, transition: ShapeTransition) -> ShapeId {
        let index = self.shapes[shape.index()]
            .lookup_index
            .take()
            .expect("an owned dictionary has its index");
        let index = index
            .extended_by(transition)
            .expect("an owned dictionary deletes only keys it holds");
        let entry = &mut self.shapes[shape.index()];
        entry.lookup_index = OnceCell::from(index);
        entry.facts = entry.facts.extended_by(transition);
        shape
    }

    /// Whether `shape` is an owned dictionary past its shape-making edits, which its deletes and
    /// descriptor edits change in place: no hint may name it (`Vm::own_data_field_hint`).
    pub(in crate::vm) fn owned_shape_edits_in_place(&self, shape: ShapeId) -> bool {
        let entry = &self.shapes[shape.index()];
        is_owned(entry)
            && entry
                .lookup_index
                .get()
                .is_some_and(|index| index.edits > SHAPE_MAKING_EDITS)
    }

    /// The shape `transition` makes from `shape`, with `next_storage_len` slots, entering
    /// dictionary mode when it leads there, and cached under `key` unless it is owned.
    pub(in crate::vm) fn append_transition_shape(
        &mut self,
        shape: ShapeId,
        key: Option<ShapeTransitionKey>,
        transition: ShapeTransition,
        next_storage_len: usize,
    ) -> ShapeId {
        let mut next = self.append_shape(shape, transition, next_storage_len);
        // A property-count dictionary stands for the add in the cache (`shape_transitions::origin`),
        // so every object taking it shares it; a deletion-pattern one is its object's own.
        if let Some(trigger) = self.dictionary_step(next, transition) {
            next = self.append_shape(
                next,
                ShapeTransition::Dictionary { trigger },
                next_storage_len,
            );
        }
        if let Some(key) = key.filter(|_| !is_owned(&self.shapes[next.index()])) {
            self.shape
                .transitions
                .insert(&mut self.shapes, shape, key, next);
        }
        next
    }

    /// The dictionary mode `transition`, which made `shape`, leads into: past the property
    /// count field caches address, or at a chain's second deletion, or once more of its slots
    /// are vacated than hold properties. One deletion (a temporary field dropped from every
    /// object of a layout) stays a shared, cached shape; more mean the object is used as a
    /// map, whose adds and deletes would otherwise grow a cached chain without bound that
    /// every later such object retraces without an index.
    /// The deletes and vacated rebuilds on `shape`'s chain, counted back to the last shape
    /// without any (`ShapeFacts::deletions`) and capped past `SHARED_DELETIONS`. Walked only
    /// when a delete makes a shape the transition cache did not hold.
    fn chain_deletions(&self, shape: ShapeId) -> usize {
        let mut count = 0;
        let mut cursor = Some(shape);
        while let Some(id) = cursor
            && count <= SHARED_DELETIONS
        {
            let entry = &self.shapes[id.index()];
            if !entry.facts.deletions() {
                break;
            }
            count += usize::from(entry.transition.is_deletion());
            cursor = entry.parent();
        }
        count
    }

    fn dictionary_step(
        &self,
        shape: ShapeId,
        transition: ShapeTransition,
    ) -> Option<DictionaryTrigger> {
        let entry = &self.shapes[shape.index()];
        let storage_len = entry.storage_len();
        match transition {
            _ if entry.is_dictionary() => None,
            ShapeTransition::Add { .. } => (storage_len > object::FIELD_CACHE_SLOT_CAPACITY)
                .then_some(DictionaryTrigger::PropertyCount),
            ShapeTransition::Delete { .. } => {
                let repeated = self.chain_deletions(shape) > SHARED_DELETIONS;
                (repeated || mostly_vacated(storage_len, self.shape_entry_count(shape)))
                    .then_some(DictionaryTrigger::DeletionPattern)
            }
            _ => None,
        }
    }

    /// The values of owned dictionary `object` in the order `index` packs its live slots.
    fn packed_values(&self, object: Value, index: &mut ShapeLookupIndex) -> Vec<Value> {
        let data = self
            .object_data(object)
            .expect("an owned dictionary has its object");
        (index.pack().into_iter())
            .map(|slot| {
                self.heap
                    .property_get(data, slot as usize)
                    .unwrap_or(Value::DELETED)
            })
            .collect()
    }

    /// Packs owned dictionary `object`, of `shape`, into a shape whose slots hold its live
    /// properties in definition order, once most of its slots are vacated. Adds append slots,
    /// so an object used as a map otherwise kept one for every key it ever held: its storage,
    /// for-in and collections grew with every add, however few properties it kept.
    pub(in crate::vm) fn pack_owned_dictionary(&mut self, object: Value, shape: ShapeId) {
        let storage_len = self.shapes[shape.index()].storage_len();
        if !is_owned(&self.shapes[shape.index()])
            || !mostly_vacated(storage_len, self.shape_entry_count(shape))
        {
            return;
        }
        let Some(mut index) = self.shapes[shape.index()].lookup_index.take() else {
            return;
        };
        let values = self.packed_values(object, &mut index);
        // The packed shape starts a chain of its own, so the shapes its adds made are garbage.
        let parent = provenance::metadata_transitions(&self.shapes, shape)
            .collect::<Vec<_>>()
            .into_iter()
            .fold(ROOT_SHAPE, |parent, transition| {
                self.append_cached_shape_transition(parent, transition)
            });
        let packed_shape = self.shape_ids.mint();
        let child = owned_dictionary_shape(
            parent,
            self.shapes[shape.index()].facts,
            values.len(),
            index,
        );
        debug_assert_eq!(packed_shape.index(), self.shapes.len());
        self.shapes.push(child);
        self.heap.register_property_shape(
            packed_shape,
            values.len(),
            Some((parent, self.shapes[parent.index()].storage_len())),
        );
        self.heap
            .initialize_object_properties(object, packed_shape, &values);
        self.heap.set_object_shape(object, packed_shape);
    }
}
