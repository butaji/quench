//! A shape's lookup index: its live properties by key, derived from its transition chain.
use quench_rows::SlotIndex;

use super::property_key::PropertyKey;
use super::*;
use quench_edge::ShapeId;

/// One slot's live property and attributes (`ShapeLookupIndex::slot_entries`).
type SlotEntry = Option<(PropertyKey, ShapeAttributes)>;

pub(super) fn derive_shape_lookup_index(shapes: &[Shape], shape: ShapeId) -> ShapeLookupIndex {
    ShapeLookupIndex::from_slots(&active_shape_attributes(shapes, shape))
}

/// The same slot sequence drives lookup, tracing and startup intrinsics.
/// Adds append in definition order. Deleting a slot leaves a hole, so a
/// later add of the same key has a new position and its own attributes.
pub(super) fn active_shape_attributes(
    shapes: &[Shape],
    shape: ShapeId,
) -> Vec<SlotEntry> {
    owned_dictionary::owned_slots(shapes, shape)
        .unwrap_or_else(|| chain_shape_attributes(shapes, shape))
}

fn chain_shape_attributes(
    shapes: &[Shape],
    shape: ShapeId,
) -> Vec<SlotEntry> {
    // Both vectors are sized exactly: collections call this for every rooted shape.
    let ancestors = || std::iter::successors(Some(shape), |&id| shapes[id.index()].parent());
    let mut chain = Vec::with_capacity(ancestors().count());
    chain.extend(ancestors());
    chain.reverse();

    let mut entries = Vec::with_capacity(shapes[shape.index()].storage_len());
    for id in chain {
        match shapes[id.index()].transition {
            ShapeTransition::Add {
                key, attributes, ..
            } => {
                entries.push(Some((key, attributes.shape())));
            }
            ShapeTransition::Delete { slot, .. } => {
                if let Some(entry) = entries.get_mut(slot as usize) {
                    *entry = None;
                }
            }
            ShapeTransition::Descriptor { slot, attributes } => {
                if let Some(Some((_, current))) = entries.get_mut(slot as usize) {
                    *current = attributes;
                }
            }
            ShapeTransition::Vacant => entries.push(None),
            ShapeTransition::Root
            | ShapeTransition::FunctionName { .. }
            | ShapeTransition::FunctionNameReconfigured
            | ShapeTransition::FunctionLengthReconfigured
            | ShapeTransition::Constructed { .. }
            | ShapeTransition::Dictionary { .. } => {}
        }
    }
    entries
}

/// Stores `attributes` for `slot` in a slot-indexed table (`ShapeLookupIndex::attributes`),
/// growing it to reach the slot; `None` clears the slot to the default.
pub(super) fn set_stored_attributes(
    stored: &mut Vec<Option<ShapeAttributes>>,
    slot: u32,
    attributes: Option<ShapeAttributes>,
) {
    let slot = slot as usize;
    if attributes.is_some() && stored.len() <= slot {
        stored.resize(slot + 1, None);
    }
    if let Some(entry) = stored.get_mut(slot) {
        *entry = attributes;
    }
}

/// The slot of an entry whose property was deleted (`ShapeLookupIndex::remove`).
pub(super) const VACANT_SLOT: u32 = u32::MAX;

/// A shape's properties in definition order with their slots (`Vm::shape_entries`): read
/// from its lookup index where it has one, else from its transition chain.
#[derive(Clone)]
pub(super) enum ShapeEntries<'a> {
    Indexed(std::slice::Iter<'a, (PropertyKey, u32)>),
    Walked(smallvec::IntoIter<[(PropertyKey, u32); WALKED_SHAPE_ENTRIES]>),
}

/// The entries a walked shape keeps inline (`ShapeEntries::Walked`); a wider chain spills.
const WALKED_SHAPE_ENTRIES: usize = 8;
/// How many vacant entries per live one a dictionary tolerates before it compacts.
const VACANT_PER_LIVE_LIMIT: usize = 2;

impl Iterator for ShapeEntries<'_> {
    type Item = (PropertyKey, u32);
    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        match self {
            Self::Indexed(entries) => entries.find(|(_, slot)| *slot != VACANT_SLOT).copied(),
            Self::Walked(entries) => entries.next(),
        }
    }
}

impl Vm {
    /// The properties of `shape` in definition order, with their slots.
    ///
    /// A shape without a lookup index whose chain holds no deletion and is no dictionary
    /// lists exactly its chain's adds, each of a key the chain lacked
    /// (`transition_data_property_shape`): those are read off the chain, so listing a
    /// shape's keys (`Object.keys`, a spread, a copy) gives it no lookup index. An index,
    /// one boxed record with its entries, positions and attributes, cost several times the
    /// shape itself on every shape whose keys a program ever listed. A wide shape listed
    /// again and again still earns its index (`note_long_shape_walk`).
    pub(super) fn shape_entries(&self, shape: ShapeId) -> ShapeEntries<'_> {
        if let Some(entries) = self.walked_shape_entries(shape) {
            return ShapeEntries::Walked(entries.into_iter());
        }
        ShapeEntries::Indexed(self.shape_lookup_index(shape).entries.iter())
    }
    /// How many properties `shape` holds.
    pub(super) fn shape_entry_count(&self, shape: ShapeId) -> usize {
        let mut count = 0usize;
        match self.walk_shape_adds(shape, |_, _| count += 1) {
            Some(()) => count,
            None => self.shape_lookup_index(shape).live_len(),
        }
    }
    /// `shape`'s entries read off its chain, when it has no lookup index and its chain makes
    /// them exactly its adds (`shape_entries`).
    fn walked_shape_entries(
        &self,
        shape: ShapeId,
    ) -> Option<smallvec::SmallVec<[(PropertyKey, u32); WALKED_SHAPE_ENTRIES]>> {
        let mut entries = smallvec::SmallVec::<[(PropertyKey, u32); WALKED_SHAPE_ENTRIES]>::new();
        self.walk_shape_adds(shape, |key, slot| entries.push((key, slot)))?;
        entries.reverse();
        Some(entries)
    }
    /// Visits `shape`'s adds newest first, when `walked_shape_entries` holds for it; `None`
    /// (nothing visited) otherwise.
    fn walk_shape_adds(&self, shape: ShapeId, mut visit: impl FnMut(PropertyKey, u32)) -> Option<()> {
        let entry = &self.shapes[shape.index()];
        if entry.lookup_index.get().is_some() || entry.is_dictionary() || entry.facts.deletions() {
            return None;
        }
        let mut current = Some(shape);
        let mut distance = 0usize;
        while let Some(id) = current {
            let link = &self.shapes[id.index()];
            if let ShapeTransition::Add { key, slot, .. } = link.transition {
                visit(key, slot);
            }
            current = link.parent();
            distance += 1;
        }
        if distance >= super::object::SHAPE_INDEX_WALK_DISTANCE {
            self.note_long_shape_walk(shape);
        }
        Some(())
    }
    /// Visits each of `shape`'s live properties with its slot, in no set order: off its chain
    /// where that holds them all (`walk_shape_adds`), else off its index. Nothing is copied.
    pub(super) fn visit_shape_entries(&self, shape: ShapeId, mut visit: impl FnMut(PropertyKey, u32)) {
        if self.walk_shape_adds(shape, &mut visit).is_some() {
            return;
        }
        let index = self.shape_lookup_index(shape);
        for &(key, slot) in index.entries.iter().filter(|(_, slot)| *slot != VACANT_SLOT) {
            visit(key, slot);
        }
    }
    pub(super) fn shape_lookup_index(&self, shape: ShapeId) -> &ShapeLookupIndex {
        self.shapes[shape.index()]
            .lookup_index
            .get_or_init(|| Box::new(derive_shape_lookup_index(&self.shapes, shape)))
    }
}

impl ShapeLookupIndex {
    /// Each of `storage_len` slots' live property and attributes, as a shape chain derives
    /// them (`active_shape_attributes`).
    pub(super) fn slot_entries(
        &self,
        storage_len: usize,
    ) -> Vec<SlotEntry> {
        let mut slots = vec![None; storage_len];
        for &(key, slot) in self.live_entries() {
            slots[slot as usize] = Some((key, self.stored_attributes(slot)));
        }
        slots
    }
    /// The slot's stored attributes: the default ones where none is stored.
    pub(in crate::vm) fn stored_attributes(&self, slot: u32) -> ShapeAttributes {
        (self.attributes.get(slot as usize).copied().flatten()).unwrap_or(DEFAULT_SHAPE_ATTRIBUTES)
    }
    /// The index `slot_entries` describes: the live properties in slot order, which is an
    /// object's definition order.
    pub(super) fn from_slots(slots: &[SlotEntry]) -> Self {
        let live = slots.iter().filter(|entry| entry.is_some()).count();
        let mut entries = Vec::with_capacity(live);
        let mut attributes = Vec::new();
        for (slot, &entry) in slots.iter().enumerate() {
            let Some((key, value)) = entry else { continue };
            entries.push((key, slot as u32));
            if value != DEFAULT_SHAPE_ATTRIBUTES {
                set_stored_attributes(&mut attributes, slot as u32, Some(value));
            }
        }
        Self::new(entries, attributes)
    }
    /// The live properties in definition order, with their slots.
    pub(super) fn live_entries(&self) -> impl Iterator<Item = &(PropertyKey, u32)> + Clone {
        self.entries.iter().filter(|(_, slot)| *slot != VACANT_SLOT)
    }
    /// How many properties the shape holds: only live entries have positions.
    fn live_len(&self) -> usize {
        self.positions.len()
    }
    /// Drops `key`, deleted from `slot`, keeping the rest in definition order: what
    /// `derive_shape_lookup_index` derives past a deletion, without walking the chain again.
    /// The entry is only marked vacant, so a deletion costs one hash removal; an object used
    /// as a map (add and delete in turn) would otherwise shift and renumber every later entry
    /// on each deletion. Once vacant entries outnumber live ones they are compacted, which
    /// keeps the work per deletion constant on average.
    pub(super) fn remove(&mut self, key: PropertyKey, slot: u32) -> Option<()> {
        let entries = &self.entries;
        let found = self.positions.find_entry(Self::key_hash(key), |&position| {
            entries[position as usize].0 == key
        });
        let position = found.ok()?.remove().0;
        self.entries[position as usize].1 = VACANT_SLOT;
        set_stored_attributes(&mut self.attributes, slot, None);
        if self.entries.len() > VACANT_PER_LIVE_LIMIT * self.live_len() {
            self.compact();
        }
        Some(())
    }
    /// Renumbers the live properties' slots in definition order, as an owned dictionary packs
    /// its storage, and returns each one's former slot.
    pub(super) fn pack(&mut self) -> Vec<u32> {
        if self.entries.len() != self.live_len() {
            self.compact();
        }
        let former: Vec<u32> = self.entries.iter().map(|&(_, slot)| slot).collect();
        self.entries
            .iter_mut()
            .zip(0..)
            .for_each(|(entry, packed)| entry.1 = packed);
        self.attributes = former
            .iter()
            .map(|&slot| self.attributes.get(slot as usize).copied().flatten())
            .collect();
        former
    }
    /// Drops the vacant entries and renumbers the live ones' positions.
    fn compact(&mut self) {
        self.entries.retain(|(_, slot)| *slot != VACANT_SLOT);
        self.positions.clear();
        for (position, &(key, _)) in self.entries.iter().enumerate() {
            let entries = &self.entries;
            self.positions
                .insert_unique(Self::key_hash(key), position as u32, |&position| {
                    Self::key_hash(entries[position as usize].0)
                });
        }
    }
}

mod owned_dictionary;
pub(super) use owned_dictionary::{
    owned_dictionaries, rebuild_owned_dictionary,
    restore_owned_dictionaries,
};

#[cfg(test)]
mod tests;

/// Transitions an attribute walk may take before it counts toward its shape's lookup index
/// (`Vm::note_long_shape_walk`): a walk this long costs more than the index's one probe.
const SHAPE_ATTRIBUTE_WALK_DISTANCE: usize = 4;

impl ShapeTransition {
    /// Whether this transition empties a slot: a property's delete, or a slot left vacant when
    /// the chain was rebuilt (`ShapeFacts::DELETIONS`).
    pub(super) fn is_deletion(self) -> bool {
        matches!(self, Self::Delete { .. } | Self::Vacant)
    }

    /// The attributes this transition gives `slot`, where it describes that slot.
    fn slot_attributes(self, slot: SlotIndex) -> Option<ShapeAttributes> {
        let slot = slot.word();
        match self {
            Self::Descriptor {
                slot: described,
                attributes,
            } if described == slot => Some(attributes),
            Self::Add {
                slot: described,
                attributes,
                ..
            } if described == slot => Some(attributes.shape()),
            Self::Delete {
                slot: described, ..
            } if described == slot => Some(DEFAULT_SHAPE_ATTRIBUTES),
            _ => None,
        }
    }
}

impl Vm {
    /// The attributes the nearest transition describing `slot` gives it, walking `shape`'s
    /// chain. A shape whose walks keep running long earns its lookup index, which answers in
    /// one probe (`shape_slot_attributes`).
    pub(super) fn walked_shape_attribute(
        &self,
        shape: ShapeId,
        slot: SlotIndex,
    ) -> Option<ShapeAttributes> {
        let mut current = Some(shape);
        let mut distance = 0;
        while let Some(id) = current {
            let entry = &self.shapes[id.index()];
            if let Some(attributes) = entry.transition.slot_attributes(slot) {
                if distance >= SHAPE_ATTRIBUTE_WALK_DISTANCE {
                    self.note_long_shape_walk(shape);
                }
                return Some(attributes);
            }
            current = entry.parent();
            distance += 1;
        }
        None
    }
}
