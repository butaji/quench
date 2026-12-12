//! A megamorphic field site's entries past its inline ways: one flat, open-addressed array of
//! `FieldCache`, keyed by each entry's own receiver and holder shapes (Fibonacci hashing,
//! linear probing; Knuth, TAOCP 6.4). The key lives in the entry, so the table stores nothing
//! besides the entries, and empty ways hold `EMPTY_CACHE`.

use super::{EMPTY_CACHE, FIELD_MEGAMORPHIC_LIMIT, FieldCache};
use crate::staged::field_cache_layout::FieldCacheWords;
use crate::vm::tier_policy::POLYMORPHISM;
use crate::vm::wtf16::FIBONACCI_MULTIPLIER;

/// Ways per live entry at most: a half-full table keeps every probe run short.
const WAYS_PER_ENTRY: usize = 2;

pub(in crate::vm) struct FieldOverflow {
    ways: Box<[FieldCache]>,
    len: usize,
}

impl FieldOverflow {
    /// The table holding `entries`, the inline ways a site outgrew.
    pub(in crate::vm) fn of(entries: &[FieldCache]) -> Self {
        let mut table = Self {
            ways: vec![EMPTY_CACHE; (POLYMORPHISM * WAYS_PER_ENTRY).next_power_of_two()]
                .into_boxed_slice(),
            len: 0,
        };
        entries.iter().for_each(|entry| table.insert(*entry));
        table
    }

    #[inline]
    pub(in crate::vm) fn get(&self, receiver: u32, holder: u32) -> Option<FieldCache> {
        let way = self.ways[self.way(receiver, holder)];
        (way != EMPTY_CACHE).then_some(way)
    }

    /// Records `cache`, replacing the entry for its shapes. A new pair past
    /// `FIELD_MEGAMORPHIC_LIMIT` entries is not recorded: its reads take the generic path.
    pub(in crate::vm) fn insert(&mut self, cache: FieldCache) {
        let mut way = self.way(cache.receiver, cache.holder);
        if self.ways[way] == EMPTY_CACHE {
            if self.len == FIELD_MEGAMORPHIC_LIMIT {
                return;
            }
            if (self.len + 1) * WAYS_PER_ENTRY > self.ways.len() {
                self.grow();
                way = self.way(cache.receiver, cache.holder);
            }
            self.len += 1;
        }
        self.ways[way] = cache;
    }

    pub(in crate::vm) fn values(&self) -> impl Iterator<Item = &FieldCache> {
        self.ways.iter().filter(|way| **way != EMPTY_CACHE)
    }

    #[cfg(test)]
    pub(in crate::vm) fn len(&self) -> usize {
        self.len
    }

    /// The way holding the entry for `receiver` and `holder`, else the empty way where it goes.
    #[inline]
    fn way(&self, receiver: u32, holder: u32) -> usize {
        let mask = self.ways.len() - 1;
        let key = FieldCacheWords::pair_key(receiver, holder);
        let mut way = (key.wrapping_mul(FIBONACCI_MULTIPLIER) >> (u64::BITS - mask.count_ones()))
            as usize;
        loop {
            let entry = &self.ways[way];
            if *entry == EMPTY_CACHE || (entry.receiver == receiver && entry.holder == holder) {
                return way;
            }
            way = (way + 1) & mask;
        }
    }

    fn grow(&mut self) {
        let doubled = vec![EMPTY_CACHE; self.ways.len() * 2].into_boxed_slice();
        let old = std::mem::replace(&mut self.ways, doubled);
        self.len = 0;
        old.iter()
            .filter(|way| **way != EMPTY_CACHE)
            .for_each(|entry| self.insert(*entry));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(receiver: u32, holder: u32, slot: u16) -> FieldCache {
        FieldCache { receiver, holder, slot, ..EMPTY_CACHE }
    }

    #[test]
    fn every_recorded_pair_is_found_and_a_rerecord_replaces_it() {
        let mut table = FieldOverflow::of(&[entry(1, 1 ^ 7, 3)]);
        let limit = u32::try_from(FIELD_MEGAMORPHIC_LIMIT).unwrap();
        (0..limit).for_each(|shape| table.insert(entry(shape, shape ^ 7, shape as u16)));
        assert_eq!(table.get(1, 1 ^ 7).map(|found| found.slot), Some(1));
        table.insert(entry(5, 5 ^ 7, 99));
        assert_eq!(table.len(), FIELD_MEGAMORPHIC_LIMIT);
        assert_eq!(table.get(5, 5 ^ 7).map(|found| found.slot), Some(99));
        assert!((0..limit).all(|shape| table.get(shape, shape ^ 7).is_some()));
        assert_eq!(table.values().count(), FIELD_MEGAMORPHIC_LIMIT);
    }

    #[test]
    fn a_pair_past_the_limit_is_not_recorded() {
        let mut table = FieldOverflow::of(&[]);
        let limit = u32::try_from(FIELD_MEGAMORPHIC_LIMIT).unwrap();
        (0..limit).for_each(|shape| table.insert(entry(shape, 0, 1)));
        table.insert(entry(limit, 0, 1));
        assert!(table.get(limit, 0).is_none());
        assert_eq!(table.len(), FIELD_MEGAMORPHIC_LIMIT);
    }
}
