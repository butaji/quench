//! A shape with one shared transition holds it in `last_child`. Only a branch
//! needs hash slots. Each slot holds a child id and the high half of its hash.
//! The child's shape supplies the parent and key. Snapshots keep the inline
//! child with its parent and copy the branch slots as they are.

use super::property_key::PropertyKey;
use super::{NO_LAST_CHILD, Shape, ShapeFacts, ShapeTransition, ShapeTransitionKey};
use quench_edge::ShapeId;
use std::hash::{Hash, Hasher};

/// A slot no child holds: no child id is `u32::MAX` (`NO_LAST_CHILD`).
const EMPTY: u64 = u64::MAX;
/// The fewest slots an index allocates.
const MIN_SLOTS: usize = 16;
/// The high half of a hash, where a slot keeps its hash.
const HASH_HIGH_SHIFT: u32 = 32;
/// The index is at most half full: it holds twice as many slots as children.
const HALF_FULL_RATIO: usize = 2;

#[derive(Default)]
pub(super) struct ShapeTransitionIndex {
    /// Open-addressed slots, a power of two of them, probed linearly from `home` and at most
    /// half full; each holds `slot_of(hash, child)` or `EMPTY`.
    slots: Vec<u64>,
    len: usize,
    names: ChainNames,
}

/// A missed transition is published once, after appending its child. Appending shapes
/// does not edit the branch table. Only publishing another transition can move its slots.
pub(super) struct VacantTransition {
    parent: ShapeId,
    branch: Option<Branch>,
}

/// Only a parent with an existing child needs a hash or a table position.
enum Branch {
    Split { hash: u64 },
    Extend { hash: u64, at: usize },
}

/// Upper bound on string atoms introduced by any chain. Atom zero is
/// conservatively possible even in an empty table. Owned dictionaries keep
/// keys outside the chain and must consult their own index first.
#[derive(Default)]
struct ChainNames(crate::bytecode::Atom);

impl ChainNames {
    #[inline]
    fn include(&mut self, shape: &Shape) {
        if let ShapeTransition::Add {
            key: PropertyKey::String(atom),
            ..
        } = shape.transition
        {
            self.0 = self.0.max(atom);
        }
    }
}

/// The slot word of `child` indexed under `hash`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn slot_of(hash: u64, child: ShapeId) -> u64 {
    (hash & !u64::from(u32::MAX)) | u64::from(child.raw())
}

/// The first slot a probe for `hash` (or a slot word holding it) reads: from the hash's high
/// half, the part a slot keeps, so a slot is placed again from itself as the index grows.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn home(hash: u64, mask: usize) -> usize {
    (hash >> HASH_HIGH_SHIFT) as usize & mask
}

/// The shape whose parent and transition a cached child stands for: the child itself, or the
/// add shape below it when a property-count dictionary transition followed that add.
fn origin<'a>(shapes: &'a [Shape], shape: &'a Shape) -> &'a Shape {
    match (shape.transition, shape.parent()) {
        (ShapeTransition::Dictionary { .. }, Some(parent)) => &shapes[parent.index()],
        _ => shape,
    }
}

fn hash(parent: ShapeId, key: ShapeTransitionKey) -> u64 {
    let mut hasher = rustc_hash::FxHasher::default();
    (parent.raw(), key).hash(&mut hasher);
    hasher.finish()
}

/// Whether `child` is the cached transition from `parent` by `key`.
#[inline]
fn is_transition(shapes: &[Shape], child: ShapeId, parent: ShapeId, key: ShapeTransitionKey) -> bool {
    let origin = origin(shapes, &shapes[child.index()]);
    if origin.parent != parent.raw() {
        return false;
    }
    // A property add, the transition most probes ask for, compares its own fields.
    match (origin.transition, key) {
        (
            ShapeTransition::Add {
                key: added,
                attributes: added_attributes,
                ..
            },
            ShapeTransitionKey::Add(sought, attributes),
        ) => added == sought && added_attributes == attributes,
        (transition, key) => transition.cache_key() == Some(key),
    }
}

impl ShapeTransitionIndex {
    /// Publish a transition and its facts together, even for uncached shapes.
    #[inline]
    pub(super) fn append(&mut self, shapes: &mut Vec<Shape>, child: Shape) -> ShapeId {
        self.names.include(&child);
        Shape::push(shapes, child)
    }

    #[inline]
    pub(super) fn excludes_chain_key(&self, key: PropertyKey) -> bool {
        matches!(key, PropertyKey::String(atom) if atom > self.names.0)
    }

    /// Both ordinary growth and compaction publish through the same probe. Private
    /// transitions have no key and never acquire a place in the shared index.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn entry(
        &self,
        shapes: &[Shape],
        parent: ShapeId,
        transition: ShapeTransition,
    ) -> Result<ShapeId, Option<VacantTransition>> {
        let Some(key) = transition.cache_key() else {
            return Err(None);
        };
        self.probe(shapes, parent, key).map_err(Some)
    }

    #[inline]
    pub(super) fn get(
        &self,
        shapes: &[Shape],
        parent: ShapeId,
        key: ShapeTransitionKey,
    ) -> Option<ShapeId> {
        self.probe(shapes, parent, key).ok()
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn probe(
        &self,
        shapes: &[Shape],
        parent: ShapeId,
        key: ShapeTransitionKey,
    ) -> Result<ShapeId, VacantTransition> {
        let last = shapes[parent.index()].last_child.get();
        if last == NO_LAST_CHILD {
            return Err(VacantTransition { parent, branch: None });
        }
        self.probe_child(shapes, parent, ShapeId::from_raw(last), key)
    }

    /// Keep the key local to the caller until there is a child to compare it with.
    #[inline(never)]
    fn probe_child(
        &self,
        shapes: &[Shape],
        parent: ShapeId,
        last: ShapeId,
        key: ShapeTransitionKey,
    ) -> Result<ShapeId, VacantTransition> {
        let entry = &shapes[parent.index()];
        let missed = |branch| Err(VacantTransition { parent, branch: Some(branch) });
        if is_transition(shapes, last, parent, key) {
            return Ok(last);
        }
        let hash = hash(parent, key);
        if entry.facts.children() == 1 {
            return missed(Branch::Split { hash });
        }
        let mask = self.slots.len() - 1;
        let mut at = home(hash, mask);
        loop {
            let slot = self.slots[at];
            if slot == EMPTY {
                return missed(Branch::Extend { hash, at });
            }
            let child = ShapeId::from_raw(slot as u32);
            if (slot ^ hash) >> HASH_HIGH_SHIFT == 0 && is_transition(shapes, child, parent, key) {
                entry.last_child.set(child.raw());
                return Ok(child);
            }
            at = (at + 1) & mask;
        }
    }

    #[inline]
    pub(super) fn insert(
        &mut self,
        shapes: &mut [Shape],
        vacant: VacantTransition,
        child: ShapeId,
    ) {
        let entry = &mut shapes[vacant.parent.index()];
        let previous = entry.last_child.replace(child.raw());
        let Some(branch) = vacant.branch else {
            entry.facts = entry.facts.with_children(1);
            return;
        };
        self.insert_branch(shapes, vacant.parent, ShapeId::from_raw(previous), child, branch);
    }

    #[inline(never)]
    fn insert_branch(
        &mut self,
        shapes: &mut [Shape],
        parent: ShapeId,
        previous: ShapeId,
        child: ShapeId,
        branch: Branch,
    ) {
        match branch {
            Branch::Split { hash: child_hash } => {
                let entry = &mut shapes[parent.index()];
                entry.facts = entry.facts.with_children(ShapeFacts::CHILDREN_MANY);
                let first = origin(shapes, &shapes[previous.index()]);
                let key = first.transition.cache_key().expect("shared transition");
                self.reserve(2);
                self.place(slot_of(hash(parent, key), previous));
                self.place(slot_of(child_hash, child));
            }
            Branch::Extend { hash, at } => {
                let word = slot_of(hash, child);
                if self.reserve(1) {
                    self.place(word);
                } else {
                    self.occupy(at, word);
                }
            }
        }
    }

    /// Whether a resize changed the probe mask. A split publishes two children at once.
    fn reserve(&mut self, additional: usize) -> bool {
        if (self.len + additional) * HALF_FULL_RATIO <= self.slots.len() {
            return false;
        }
        self.grow();
        true
    }

    fn place(&mut self, slot: u64) {
        let mask = self.slots.len() - 1;
        let mut at = home(slot, mask);
        while self.slots[at] != EMPTY {
            at = (at + 1) & mask;
        }
        self.occupy(at, slot);
    }

    fn occupy(&mut self, at: usize, slot: u64) {
        debug_assert_eq!(self.slots[at], EMPTY);
        self.slots[at] = slot;
        self.len += 1;
    }

    /// Doubles the slots, placing each child again by its hash. It runs only when the index
    /// fills, so its allocation is amortized over the inserts that filled it.
    #[cold]
    fn grow(&mut self) {
        let slots = (self.slots.len() * HALF_FULL_RATIO).max(MIN_SLOTS);
        let old = std::mem::replace(&mut self.slots, vec![EMPTY; slots]);
        self.len = 0;
        for slot in old.into_iter().filter(|&slot| slot != EMPTY) {
            self.place(slot);
        }
    }

    pub(super) fn clear(&mut self) {
        *self = Self::default();
    }

    /// Every indexed child.
    #[cfg(test)]
    pub(super) fn children(&self) -> impl Iterator<Item = ShapeId> + '_ {
        self.slots
            .iter()
            .filter(|&&slot| slot != EMPTY)
            .map(|&slot| ShapeId::from_raw(slot as u32))
    }

    /// The slots, as a snapshot keeps them (`crate::snapshot`).
    pub(super) fn slots(&self) -> &[u64] {
        &self.slots
    }

    /// The index whose slots a snapshot kept (`slots`), for the shape table of
    /// shapes it was saved with. Each held child must be a shape of the table; the slots are
    /// otherwise taken as written, as the shape table is. Restoring runs once per loaded
    /// snapshot, never per operation, so the allocation it makes is cold.
    #[cold]
    pub(super) fn from_slots(
        shapes: &[Shape],
        slots: impl ExactSizeIterator<Item = u64>,
    ) -> Option<Self> {
        let count = slots.len();
        if count != 0 && (!count.is_power_of_two() || count < MIN_SLOTS) {
            return None;
        }
        let mut len = 0;
        let mut table = Vec::with_capacity(count);
        for slot in slots {
            if slot != EMPTY {
                if slot as u32 as usize >= shapes.len() {
                    return None;
                }
                len += 1;
            }
            table.push(slot);
        }
        let mut names = ChainNames::default();
        for shape in shapes {
            names.include(shape);
        }
        (len * HALF_FULL_RATIO <= count).then_some(Self {
            slots: table,
            len,
            names,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bytecode::Atom;
    use crate::vm::{
        DEFAULT_SHAPE_ATTRIBUTES, DataAttributes, DictionaryTrigger, ROOT_SHAPE,
    };

    /// Pushes an add of `key` from the root shape and the dictionary shape that enters from
    /// it, returning both ids.
    fn push_add_and_dictionary(
        shapes: &mut Vec<Shape>,
        key: PropertyKey,
        attributes: DataAttributes,
    ) -> (ShapeId, ShapeId) {
        let root = ROOT_SHAPE;
        let facts = shapes[0].facts;
        let added = Shape::push(shapes, Shape::child(
            Some(root),
            ShapeTransition::Add {
                key,
                slot: quench_rows::SlotIndex::from_word(0),
                attributes: crate::vm::AddAttributes::data(attributes),
            },
            1,
            None,
            facts,
        ));
        let facts = shapes[added.index()].facts;
        let dictionary = Shape::push(shapes, Shape::child(
            Some(added),
            ShapeTransition::Dictionary {
                trigger: DictionaryTrigger::PropertyCount,
            },
            1,
            Some(DictionaryTrigger::PropertyCount),
            facts,
        ));
        (added, dictionary)
    }

    fn assert_restored_origin(dictionary: bool) {
        let mut shapes = Shape::table();
        let mut index = ShapeTransitionIndex::default();
        let root = ROOT_SHAPE;
        let attributes = DEFAULT_SHAPE_ATTRIBUTES.data().unwrap();
        let key = PropertyKey::string(Atom::from_raw(0));
        let (added, wrapped) = push_add_and_dictionary(&mut shapes, key, attributes);
        let child = if dictionary { wrapped } else { added };
        let add = ShapeTransitionKey::Add(key, crate::vm::AddAttributes::data(attributes));
        let vacant = index
            .entry(&shapes, root, shapes[added.index()].transition)
            .unwrap_err()
            .unwrap();
        index.insert(&mut shapes, vacant, child);
        assert!(index.slots().is_empty());
        assert_eq!(index.get(&shapes, root, add), Some(child));
        let second = PropertyKey::string(Atom::from_raw(1));
        let other = ShapeTransitionKey::Add(second, crate::vm::AddAttributes::data(attributes));
        assert_eq!(index.get(&shapes, root, other), None);
        let (sibling, _) = push_add_and_dictionary(&mut shapes, second, attributes);
        let vacant = index
            .entry(&shapes, root, shapes[sibling.index()].transition)
            .unwrap_err()
            .unwrap();
        index.insert(&mut shapes, vacant, sibling);
        assert_eq!(index.children().count(), 2);
        let restored =
            ShapeTransitionIndex::from_slots(&shapes, index.slots().iter().copied()).unwrap();
        assert!(!restored.excludes_chain_key(second));
        assert!(restored.excludes_chain_key(PropertyKey::string(Atom::from_raw(2))));
        assert_eq!(restored.get(&shapes, root, add), Some(child));
        assert_eq!(restored.get(&shapes, root, other), Some(sibling));
        assert_eq!(
            restored.get(&shapes, root, ShapeTransitionKey::FunctionName(Atom::from_raw(0))),
            None
        );
        assert!(
            ShapeTransitionIndex::from_slots(&shapes[..1], index.slots().iter().copied()).is_none()
        );
    }

    #[test]
    fn restored_slots_keep_dictionary_origins() {
        assert_restored_origin(false);
        assert_restored_origin(true);
    }
}
