//! Secondary flat dense map keyed by externally minted `HandleTable` 52-bit handles.
//!
//! Stores per-slot `(generation, T)` entries in a flat vector so lookups are O(1) with zero
//! hashing overhead and stale-generation lookups fail cleanly even when a draining older
//! generation overlaps with a newly recycled slot generation.

use super::{pack, unpack};

#[derive(Clone, Debug, Default)]
enum Slot<T> {
    #[default]
    Empty,
    One((u32, T)),
    /// Rare overlap when a secondary map still holds a draining older generation of `index`
    /// after the primary `HandleTable` recycled `index` for a newer generation.
    Many(Vec<(u32, T)>),
}

impl<T> Slot<T> {
    fn from_entries(mut entries: Vec<(u32, T)>) -> Self {
        match entries.len() {
            0 => Self::Empty,
            1 => Self::One(entries.pop().expect("single entry")),
            _ => Self::Many(entries),
        }
    }

    fn as_slice(&self) -> &[(u32, T)] {
        match self {
            Self::Empty => &[],
            Self::One(entry) => std::slice::from_ref(entry),
            Self::Many(entries) => entries.as_slice(),
        }
    }

    fn as_mut_slice(&mut self) -> &mut [(u32, T)] {
        match self {
            Self::Empty => &mut [],
            Self::One(entry) => std::slice::from_mut(entry),
            Self::Many(entries) => entries.as_mut_slice(),
        }
    }

    fn insert(&mut self, generation: u32, value: T) -> (Option<T>, bool) {
        match std::mem::take(self) {
            Self::Empty => {
                *self = Self::One((generation, value));
                (None, true)
            }
            Self::One((stored, previous)) if stored == generation => {
                *self = Self::One((generation, value));
                (Some(previous), false)
            }
            Self::One(existing) => {
                *self = Self::Many(vec![existing, (generation, value)]);
                (None, true)
            }
            Self::Many(mut entries) => {
                let previous = replace_or_push(&mut entries, generation, value);
                let added = previous.is_none();
                *self = Self::Many(entries);
                (previous, added)
            }
        }
    }

    fn remove(&mut self, generation: u32) -> Option<T> {
        match std::mem::take(self) {
            Self::Empty => None,
            Self::One((stored, value)) if stored == generation => Some(value),
            other @ Self::One(_) => {
                *self = other;
                None
            }
            Self::Many(mut entries) => {
                let removed = entries
                    .iter()
                    .position(|(stored, _)| *stored == generation)
                    .map(|position| entries.swap_remove(position).1);
                *self = Self::from_entries(entries);
                removed
            }
        }
    }
}

fn replace_or_push<T>(entries: &mut Vec<(u32, T)>, generation: u32, value: T) -> Option<T> {
    if let Some((_, existing)) = entries.iter_mut().find(|(stored, _)| *stored == generation) {
        return Some(std::mem::replace(existing, value));
    }
    entries.push((generation, value));
    None
}

enum SlotEntries<T> {
    One(std::option::IntoIter<(u32, T)>),
    Many(std::vec::IntoIter<(u32, T)>),
}

impl<T> Iterator for SlotEntries<T> {
    type Item = (u32, T);

    fn next(&mut self) -> Option<Self::Item> {
        match self {
            Self::One(iter) => iter.next(),
            Self::Many(iter) => iter.next(),
        }
    }
}

impl<T> IntoIterator for Slot<T> {
    type Item = (u32, T);
    type IntoIter = SlotEntries<T>;

    fn into_iter(self) -> Self::IntoIter {
        match self {
            Self::Empty => SlotEntries::One(None.into_iter()),
            Self::One(entry) => SlotEntries::One(Some(entry).into_iter()),
            Self::Many(entries) => SlotEntries::Many(entries.into_iter()),
        }
    }
}

struct IndexedSlotEntries<T> {
    index: u32,
    entries: SlotEntries<T>,
}

impl<T> Iterator for IndexedSlotEntries<T> {
    type Item = (u64, T);

    fn next(&mut self) -> Option<Self::Item> {
        let (generation, value) = self.entries.next()?;
        Some((pack(self.index, generation), value))
    }
}

fn slot_entries<T>((index, slot): (usize, Slot<T>)) -> IndexedSlotEntries<T> {
    IndexedSlotEntries {
        index: index as u32,
        entries: slot.into_iter(),
    }
}

/// Owned entry iterator for [`HandleMap`].
pub(crate) struct HandleMapIntoIter<T> {
    slots: std::iter::Enumerate<std::vec::IntoIter<Slot<T>>>,
    current: Option<IndexedSlotEntries<T>>,
}

impl<T> Iterator for HandleMapIntoIter<T> {
    type Item = (u64, T);

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            if let Some(entry) = self.current.as_mut().and_then(Iterator::next) {
                return Some(entry);
            }
            self.current = Some(slot_entries(self.slots.next()?));
        }
    }
}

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
            self.slots.resize_with(index + 1, Slot::default);
        }
        let (previous, added) = self.slots[index].insert(generation, value);
        if added {
            self.len += 1;
        }
        previous
    }

    pub(crate) fn get(&self, handle: u64) -> Option<&T> {
        let (index, generation) = unpack(handle)?;
        let slot = self.slots.get(index)?;
        slot.as_slice()
            .iter()
            .find_map(|(stored, value)| (*stored == generation).then_some(value))
    }

    pub(crate) fn get_mut(&mut self, handle: u64) -> Option<&mut T> {
        let (index, generation) = unpack(handle)?;
        let slot = self.slots.get_mut(index)?;
        slot.as_mut_slice()
            .iter_mut()
            .find_map(|(stored, value)| (*stored == generation).then_some(value))
    }

    pub(crate) fn contains_key(&self, handle: u64) -> bool {
        self.get(handle).is_some()
    }

    pub(crate) fn remove(&mut self, handle: u64) -> Option<T> {
        let (index, generation) = unpack(handle)?;
        let removed = self.slots.get_mut(index)?.remove(generation)?;
        self.len -= 1;
        Some(removed)
    }

    pub(crate) fn keys(&self) -> impl Iterator<Item = u64> + '_ {
        self.iter().map(|(handle, _)| handle)
    }

    pub(crate) fn values(&self) -> impl Iterator<Item = &T> + '_ {
        self.slots
            .iter()
            .flat_map(|slot| slot.as_slice().iter().map(|(_, value)| value))
    }

    pub(crate) fn values_mut(&mut self) -> impl Iterator<Item = &mut T> + '_ {
        self.slots
            .iter_mut()
            .flat_map(|slot| slot.as_mut_slice().iter_mut().map(|(_, value)| value))
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = (u64, &T)> + '_ {
        self.slots.iter().enumerate().flat_map(|(index, slot)| {
            slot.as_slice()
                .iter()
                .map(move |(generation, value)| (pack(index as u32, *generation), value))
        })
    }

    pub(crate) fn iter_mut(&mut self) -> impl Iterator<Item = (u64, &mut T)> + '_ {
        self.slots.iter_mut().enumerate().flat_map(|(index, slot)| {
            slot.as_mut_slice()
                .iter_mut()
                .map(move |(generation, value)| (pack(index as u32, *generation), value))
        })
    }

    pub(crate) fn drain(&mut self) -> impl Iterator<Item = (u64, T)> + '_ {
        self.len = 0;
        self.slots.drain(..).enumerate().flat_map(slot_entries)
    }
}

impl<T> IntoIterator for HandleMap<T> {
    type Item = (u64, T);
    type IntoIter = HandleMapIntoIter<T>;

    fn into_iter(self) -> Self::IntoIter {
        HandleMapIntoIter {
            slots: self.slots.into_iter().enumerate(),
            current: None,
        }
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
