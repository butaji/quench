//! Memoized enumerable string keys of a shape: what `Vm::shape_enumerable_keys` reads from a
//! non-dictionary shape, with each key's slot, for objects whose attributes the shape alone
//! decides (no side-table descriptors). Such a shape never changes, so the answer holds
//! for the shape's life, as V8's enum cache lives on its map: only shape compaction, which
//! renumbers shapes, clears the entries (`Vm::retire_dependency`). Its keys are string
//! atoms, which outlive every collection. Key strings live in the per-shape key table
//! (`object_keys::ShapeKeyTable`, read by `Vm::own_enumerable_key_values_cached`).

use super::Atom;
use std::cell::RefCell;
use std::ops::Deref;
use std::rc::Rc;
use quench_edge::ShapeId;
use quench_rows::SlotIndex;

/// Sets of `ENUMERABLE_KEY_MEMO_WAYS` entries: a power of two. A request serializes and
/// enumerates a few dozen distinct object shapes; 256 sets hold them.
const ENUMERABLE_KEY_MEMO_SETS: usize = 1 << 8;
/// Entries per set. A for-in reads the receiver's shape and each prototype's, so two shapes
/// meeting in one set read each other out on every loop under one way: a `{a, b, c}` literal
/// whose shape shared `Object.prototype`'s set walked both keys lists per for-in (15.4k Ir for
/// three keys).
const ENUMERABLE_KEY_MEMO_WAYS: usize = 2;

/// A shape's enumerable string keys in OrdinaryOwnPropertyKeys order, with their slots, and
/// whether they are the shape's whole storage in order (`contiguous`): slot `i` is key `i`,
/// so a copy reads the storage's first values in order with no slot lookup. Derefs to the
/// `(key, slot)` pairs.
#[derive(Clone)]
pub(super) struct EnumerableSlots {
    entries: Rc<[(Atom, SlotIndex)]>,
    contiguous: bool,
}

impl EnumerableSlots {
    /// The memo fact for `entries` of a shape whose storage holds `storage_len` values: contiguous
    /// when the entries are exactly slots `0..storage_len`, in order.
    pub(super) fn new(entries: Rc<[(Atom, SlotIndex)]>, storage_len: usize) -> Self {
        let contiguous = entries.len() == storage_len
            && entries
                .iter()
                .enumerate()
                .all(|(index, &(_, slot))| slot.index() == index);
        Self {
            entries,
            contiguous,
        }
    }

    /// Whether the entries are the shape's first storage slots in order (`new`).
    pub(super) fn contiguous(&self) -> bool {
        self.contiguous
    }
}

impl Deref for EnumerableSlots {
    type Target = [(Atom, SlotIndex)];

    /// The `(key, slot)` pairs in order.
    fn deref(&self) -> &Self::Target {
        &self.entries
    }
}

/// One shape's memoized keys: their atoms and slots.
struct MemoEntry {
    shape: ShapeId,
    slots: EnumerableSlots,
}

pub(super) struct EnumerableKeyMemo {
    entries: RefCell<Box<[Option<MemoEntry>]>>,
}

/// Empty until the first record, like `shape_memo::DirectMappedTable`: a program that never
/// enumerates a shape costs no entries.
impl Default for EnumerableKeyMemo {
    fn default() -> Self {
        Self {
            entries: RefCell::default(),
        }
    }
}

impl EnumerableKeyMemo {
    /// The entries of `shape`'s set.
    fn set(shape: ShapeId) -> std::ops::Range<usize> {
        let first = (shape.index() & (ENUMERABLE_KEY_MEMO_SETS - 1)) * ENUMERABLE_KEY_MEMO_WAYS;
        first..first + ENUMERABLE_KEY_MEMO_WAYS
    }

    pub(super) fn get(&self, shape: ShapeId) -> Option<EnumerableSlots> {
        let entries = self.entries.borrow();
        entries
            .get(Self::set(shape))?
            .iter()
            .flatten()
            .find(|entry| entry.shape == shape)
            .map(|entry| entry.slots.clone())
    }

    /// Records `shape` first in its set; the entries before it move one way along and the
    /// last leaves.
    pub(super) fn record(&self, shape: ShapeId, slots: EnumerableSlots) {
        let mut entries = self.entries.borrow_mut();
        if entries.is_empty() {
            *entries = (0..ENUMERABLE_KEY_MEMO_SETS * ENUMERABLE_KEY_MEMO_WAYS)
                .map(|_| None)
                .collect();
        }
        let set = &mut entries[Self::set(shape)];
        set.rotate_right(1);
        set[0] = Some(MemoEntry { shape, slots });
    }

    pub(super) fn clear(&self) {
        self.entries
            .borrow_mut()
            .iter_mut()
            .for_each(|entry| *entry = None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slots(indices: &[u32], len: usize) -> EnumerableSlots {
        let pairs = indices.iter().copied().enumerate()
            .map(|(key, index)| (Atom::from_raw(key as u32), SlotIndex::from_word(index)))
            .collect();
        EnumerableSlots::new(pairs, len)
    }

    #[test]
    fn direct_copy_requires_the_entire_run_in_enumeration_order() {
        assert!(slots(&[], 0).contiguous());
        assert!(slots(&[0, 1], 2).contiguous());
        assert!(!slots(&[0, 1], 3).contiguous());
        assert!(!slots(&[1, 0], 2).contiguous());
        assert!(!slots(&[0, 2], 3).contiguous());
    }

    #[test]
    fn collisions_and_shape_reuse_cannot_return_another_slot() {
        let memo = EnumerableKeyMemo::default();
        let shape = ShapeId::from_raw(0);
        let collision = ShapeId::from_raw(ENUMERABLE_KEY_MEMO_SETS as u32);
        let high = u32::from(u16::MAX) + 1;
        memo.record(shape, slots(&[high], high as usize + 1));
        memo.record(collision, slots(&[0], 1));
        assert_eq!(memo.get(shape).unwrap()[0].1.word(), high);
        assert!(memo.get(collision).unwrap().contiguous());
        memo.clear();
        assert!(memo.get(collision).is_none());
        assert!(memo.get(shape).is_none());
        memo.record(shape, slots(&[0], 1));
        assert!(memo.get(shape).unwrap().contiguous());
    }
}
