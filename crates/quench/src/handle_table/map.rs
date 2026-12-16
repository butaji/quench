//! Secondary flat dense map keyed by externally minted `HandleTable` 52-bit handles.
//!
//! Stores per-slot `(generation, T)` entries in a flat vector so lookups are O(1) with zero
//! hashing overhead and stale-generation lookups fail cleanly even when a draining older
//! generation overlaps with a newly recycled slot generation.

use super::{pack, unpack};
use smallvec::SmallVec;

/// Entries for one index. A draining older generation can share an index with a newer one, so a
/// slot holds several `(generation, T)` pairs; the inline capacity keeps the common single entry
/// allocation-free.
type Slot<T> = SmallVec<[(u32, T); 1]>;

/// Dense generational side-table indexed by external 52-bit handles from a `HandleTable`.
#[derive(Clone, Debug)]
pub(crate) struct HandleMap<T> {
    slots: Vec<Slot<T>>,
    len: usize,
}

impl<T> Default for HandleMap<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> HandleMap<T> {
    pub(crate) fn new() -> Self {
        Self {
            slots: Vec::new(),
            len: 0,
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.len == 0
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.len
    }

    pub(crate) fn clear(&mut self) {
        self.slots.clear();
        self.len = 0;
    }

    pub(crate) fn insert(&mut self, handle: u64, value: T) -> Option<T> {
        let Some((index, generation)) = unpack(handle) else {
            debug_assert!(false, "invalid handle inserted into HandleMap");
            return None;
        };
        if index >= self.slots.len() {
            self.slots.resize_with(index + 1, SmallVec::new);
        }
        let slot = &mut self.slots[index];
        let previous = if let Some((_, existing)) =
            slot.iter_mut().find(|(stored, _)| *stored == generation)
        {
            Some(std::mem::replace(existing, value))
        } else {
            slot.push((generation, value));
            None
        };
        if previous.is_none() {
            self.len += 1;
        }
        previous
    }

    pub(crate) fn get(&self, handle: u64) -> Option<&T> {
        let (index, generation) = unpack(handle)?;
        self.slots
            .get(index)?
            .iter()
            .find_map(|(stored, value)| (*stored == generation).then_some(value))
    }

    pub(crate) fn get_mut(&mut self, handle: u64) -> Option<&mut T> {
        let (index, generation) = unpack(handle)?;
        self.slots
            .get_mut(index)?
            .iter_mut()
            .find_map(|(stored, value)| (*stored == generation).then_some(value))
    }

    pub(crate) fn contains_key(&self, handle: u64) -> bool {
        self.get(handle).is_some()
    }

    pub(crate) fn remove(&mut self, handle: u64) -> Option<T> {
        let (index, generation) = unpack(handle)?;
        let slot = self.slots.get_mut(index)?;
        let position = slot.iter().position(|(stored, _)| *stored == generation)?;
        let (_, removed) = slot.swap_remove(position);
        self.len -= 1;
        Some(removed)
    }

    pub(crate) fn keys(&self) -> impl Iterator<Item = u64> + '_ {
        self.iter().map(|(handle, _)| handle)
    }

    pub(crate) fn values(&self) -> impl Iterator<Item = &T> + '_ {
        self.slots
            .iter()
            .flat_map(|slot| slot.iter().map(|(_, value)| value))
    }

    pub(crate) fn values_mut(&mut self) -> impl Iterator<Item = &mut T> + '_ {
        self.slots
            .iter_mut()
            .flat_map(|slot| slot.iter_mut().map(|(_, value)| value))
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = (u64, &T)> + '_ {
        self.slots.iter().enumerate().flat_map(|(index, slot)| {
            slot.iter()
                .map(move |(generation, value)| (pack(index as u32, *generation), value))
        })
    }

    pub(crate) fn iter_mut(&mut self) -> impl Iterator<Item = (u64, &mut T)> + '_ {
        self.slots.iter_mut().enumerate().flat_map(|(index, slot)| {
            slot.iter_mut()
                .map(move |(generation, value)| (pack(index as u32, *generation), value))
        })
    }

    pub(crate) fn drain(&mut self) -> impl Iterator<Item = (u64, T)> + '_ {
        self.len = 0;
        self.slots.drain(..).enumerate().flat_map(|(index, slot)| {
            slot.into_iter()
                .map(move |(generation, value)| (pack(index as u32, generation), value))
        })
    }
}

impl<T> IntoIterator for HandleMap<T> {
    type Item = (u64, T);
    type IntoIter = std::vec::IntoIter<(u64, T)>;

    fn into_iter(mut self) -> Self::IntoIter {
        self.drain().collect::<Vec<_>>().into_iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::handle_table::HandleTable;

    const FIRST_VALUE: u32 = 10;
    const UPDATED_VALUE: u32 = 20;
    const REUSED_VALUE: u32 = 30;
    const VALUE_DELTA: u32 = 5;
    const EXPECTED_PAIR_COUNT: usize = 2;
    const PAIR_FACTOR: u32 = 3;

    #[test]
    fn handle_map_tracks_generations_and_drains_cleanly() {
        let mut owner = HandleTable::new();
        let h1 = owner.insert(());
        let h2 = owner.insert(());
        let mut map = HandleMap::new();
        assert!(map.is_empty());
        assert_eq!(map.insert(h1, FIRST_VALUE), None);
        assert_eq!(map.insert(h1, UPDATED_VALUE), Some(FIRST_VALUE));
        assert_eq!(map.insert(h2, REUSED_VALUE), None);
        assert_eq!(map.len(), EXPECTED_PAIR_COUNT);
        assert!(map.contains_key(h1));

        assert_eq!(owner.remove(h1), Some(()));
        assert_eq!(map.remove(h1), Some(UPDATED_VALUE));
        assert_eq!(map.remove(h1), None);
        let reused = owner.insert(());
        assert_eq!(map.insert(reused, UPDATED_VALUE + VALUE_DELTA), None);
        assert_eq!(map.len(), EXPECTED_PAIR_COUNT);

        for (_, value) in map.iter_mut() {
            *value += VALUE_DELTA;
        }
        assert_eq!(map.keys().count(), EXPECTED_PAIR_COUNT);
        assert_eq!(
            map.values().copied().sum::<u32>(),
            REUSED_VALUE + UPDATED_VALUE + PAIR_FACTOR * VALUE_DELTA
        );
        assert_eq!(map.drain().count(), EXPECTED_PAIR_COUNT);
        assert!(map.is_empty());

        map.insert(reused, FIRST_VALUE);
        assert_eq!(
            std::mem::take(&mut map).into_iter().collect::<Vec<_>>(),
            vec![(reused, FIRST_VALUE)]
        );
    }

    #[test]
    fn handle_map_preserves_overlapping_generations_on_slot_reuse() {
        let mut owner = HandleTable::new();
        let h1 = owner.insert(());
        let mut map = HandleMap::new();
        assert_eq!(map.insert(h1, FIRST_VALUE), None);

        assert_eq!(owner.remove(h1), Some(()));
        let reused = owner.insert(());
        assert_eq!(map.insert(reused, REUSED_VALUE), None);
        assert_eq!(map.len(), EXPECTED_PAIR_COUNT);
        assert_eq!(map.get(h1), Some(&FIRST_VALUE));
        assert_eq!(map.get(reused), Some(&REUSED_VALUE));

        assert_eq!(map.insert(h1, UPDATED_VALUE), Some(FIRST_VALUE));
        assert_eq!(map.len(), EXPECTED_PAIR_COUNT);

        let mut entries = map
            .iter()
            .map(|(id, value)| (id, *value))
            .collect::<Vec<_>>();
        entries.sort_by_key(|(id, _)| *id);
        let mut expected = vec![(h1, UPDATED_VALUE), (reused, REUSED_VALUE)];
        expected.sort_by_key(|(id, _)| *id);
        assert_eq!(entries, expected);

        assert_eq!(map.remove(h1), Some(UPDATED_VALUE));
        assert_eq!(map.len(), 1);
        assert_eq!(map.remove(h1), None);
        assert_eq!(map.get(reused), Some(&REUSED_VALUE));
        assert_eq!(map.remove(reused), Some(REUSED_VALUE));
        assert!(map.is_empty());
    }
}
