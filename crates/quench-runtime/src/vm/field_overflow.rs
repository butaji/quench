//! A megamorphic field site's entries past its inline ones (`FieldCacheSet::overflow`): one flat
//! table of `FieldCache`s owned by the site, open-addressed by the receiver and holder pair
//! (`field_cache_layout::pair_key`) and kept at most half full. A free slot's receiver is
//! `NO_FIELD_RECEIVER`, which names no shape.

use quench_rows::SlotIndex;

use super::*;

/// A table holds at most one entry per `LOAD_SLOTS` slots, so a probe ends within a few.
const LOAD_SLOTS: usize = 2;

const FREE: FieldCache = FieldCache {
    receiver: NO_FIELD_RECEIVER,
    holder: NO_FIELD_HOLDER,
    slot: SlotIndex::from_word(0),
    holder_id: NO_FIELD_HOLDER_LAYOUT,
};

pub(in crate::vm) struct OverflowEntries {
    slots: Box<[FieldCache]>,
    len: usize,
}

impl OverflowEntries {
    /// The table of `entries`, whose pairs differ, sized for one more.
    pub(in crate::vm) fn of(entries: &[FieldCache]) -> Self {
        let mut table = Self::sized(entries.len() + 1);
        entries.iter().for_each(|entry| table.place(*entry));
        table
    }

    fn sized(entries: usize) -> Self {
        Self {
            slots: vec![FREE; (LOAD_SLOTS * entries).next_power_of_two()].into_boxed_slice(),
            len: 0,
        }
    }

    /// The slot of the pair's entry, or the free slot that ends its probe.
    fn position(&self, receiver: u32, holder: u32) -> usize {
        let key = field_cache_layout::pair_key(receiver, holder);
        let mask = self.slots.len() - 1;
        let mut at = crate::fibonacci::slot(key, self.slots.len().trailing_zeros());
        while !matches!(self.slots[at], entry if entry.receiver == NO_FIELD_RECEIVER
            || (entry.receiver == receiver && entry.holder == holder))
        {
            at = (at + 1) & mask;
        }
        at
    }

    fn place(&mut self, entry: FieldCache) {
        let at = self.position(entry.receiver, entry.holder);
        self.slots[at] = entry;
        self.len += 1;
    }

    pub(in crate::vm) fn get(&self, receiver: u32, holder: u32) -> Option<FieldCache> {
        Some(self.slots[self.position(receiver, holder)])
            .filter(|entry| entry.receiver != NO_FIELD_RECEIVER)
    }

    /// Records `cache`: it replaces its pair's entry, or joins while the site holds fewer than
    /// `FIELD_MEGAMORPHIC_LIMIT` entries; an unseen shape past them keeps the generic read.
    pub(in crate::vm) fn insert(&mut self, cache: FieldCache) {
        let at = self.position(cache.receiver, cache.holder);
        if self.slots[at].receiver != NO_FIELD_RECEIVER {
            self.slots[at] = cache;
        } else if self.len < FIELD_MEGAMORPHIC_LIMIT {
            if LOAD_SLOTS * (self.len + 1) > self.slots.len() {
                let mut grown = Self::sized(self.len + 1);
                self.values().for_each(|entry| grown.place(*entry));
                *self = grown;
            }
            self.place(cache);
        }
    }

    pub(in crate::vm) fn values(&self) -> impl Iterator<Item = &FieldCache> {
        self.slots
            .iter()
            .filter(|entry| entry.receiver != NO_FIELD_RECEIVER)
    }

    #[cfg(test)]
    pub(in crate::vm) fn len(&self) -> usize {
        self.len
    }
}
