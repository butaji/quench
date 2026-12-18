//! The most-recently-recorded chains of a site's inherited and accessor field entries.

use super::field_entries::{
    ACCESSOR_FIELD_CACHE_WAYS, FieldFactTables, INHERITED_FIELD_CACHE_WAYS,
};
use super::*;

/// The `next` of a chain's oldest entry, and the head of a site with none.
pub(in crate::vm) const MRU_CHAIN_END: u32 = u32::MAX;

/// An entry of a site's most-recently-recorded chain: entries link newest to oldest through
/// `next`, ending at `MRU_CHAIN_END`, and a site keeps one entry per key (`MruEntry::key`).
pub(super) trait MruEntry {
    fn key(&self) -> u64;
    fn next(&self) -> u32;
    fn set_next(&mut self, next: u32);
    fn forget(&mut self);
}

/// Storage that holds the entries of every site's chain, addressed by index.
pub(super) trait MruPool {
    type Entry: MruEntry;
    fn entry(&self, index: u32) -> &Self::Entry;
    fn entry_mut(&mut self, index: u32) -> &mut Self::Entry;
    fn push(&mut self, entry: Self::Entry) -> u32;
}

/// The index of the entry of `key` in the chain that starts at `head`, if the chain holds one.
pub(super) fn mru_index_of<P: MruPool>(pool: &P, head: u32, key: u64) -> Option<u32> {
    let mut index = head;
    while index != MRU_CHAIN_END {
        let entry = pool.entry(index);
        if entry.key() == key {
            return Some(index);
        }
        index = entry.next();
    }
    None
}

/// Records `entry` in the chain that starts at `head`: an entry of its key is
/// replaced in place, a chain of `ways` entries reuses its oldest one's storage, and any
/// other entry takes a freed index (`free`) or is added. Returns the chain's new head, or `None`
/// when the head is unchanged. `ways` is above one, so the oldest entry is never the head the new entry links to.
pub(super) fn record_mru_entry<P: MruPool>(
    pool: &mut P,
    free: &mut Vec<u32>,
    head: u32,
    ways: usize,
    mut entry: P::Entry,
) -> Option<u32> {
    let (mut index, mut previous, mut length) = (head, MRU_CHAIN_END, 0);
    while index != MRU_CHAIN_END {
        let cached = pool.entry(index);
        let next = cached.next();
        if cached.key() == entry.key() {
            entry.set_next(next);
            *pool.entry_mut(index) = entry;
            return None;
        }
        length += 1;
        if next == MRU_CHAIN_END {
            break;
        }
        (previous, index) = (index, next);
    }
    entry.set_next(head);
    let slot = if length >= ways {
        // The oldest entry, `index`, follows `previous`.
        pool.entry_mut(previous).set_next(MRU_CHAIN_END);
        *pool.entry_mut(index) = entry;
        index
    } else if let Some(slot) = free.pop() {
        *pool.entry_mut(slot) = entry;
        slot
    } else {
        pool.push(entry)
    };
    Some(slot)
}

/// Forgets the entries of the chain that starts at `head` and frees their indices for `record_mru_entry`.
fn release_mru_chain<P: MruPool>(pool: &mut P, free: &mut Vec<u32>, head: u32) {
    let mut index = head;
    while index != MRU_CHAIN_END {
        let entry = pool.entry_mut(index);
        let next = entry.next();
        entry.forget();
        free.push(index);
        index = next;
    }
}

impl FieldFactTables {
    /// Records `entry` in the accessor chain at `head`.
    pub(in crate::vm) fn record_accessor(
        &mut self,
        head: u32,
        entry: AccessorFieldCache,
    ) -> Option<u32> {
        record_mru_entry(
            &mut self.accessors,
            &mut self.free_accessors,
            head,
            ACCESSOR_FIELD_CACHE_WAYS,
            entry,
        )
    }

    /// Records `entry` in the inherited chain at `head`.
    pub(in crate::vm) fn record_inherited(
        &mut self,
        head: u32,
        entry: InheritedFieldCache,
    ) -> Option<u32> {
        record_mru_entry(
            &mut self.inherited,
            &mut self.free_inherited,
            head,
            INHERITED_FIELD_CACHE_WAYS,
            entry,
        )
    }

    /// Frees the accessor chain at `head`, which no site names any more.
    pub(in crate::vm) fn release_accessor_chain(&mut self, head: u32) {
        release_mru_chain(&mut self.accessors, &mut self.free_accessors, head);
    }

    /// Frees the inherited chain at `head`, which no site names any more.
    pub(in crate::vm) fn release_inherited_chain(&mut self, head: u32) {
        release_mru_chain(&mut self.inherited, &mut self.free_inherited, head);
    }
}

impl MruEntry for AccessorFieldCache {
    // An entry stands for a receiver layout, which holds its shape: two layouts of one shape
    // (a frozen instance beside a plain one) keep an entry each.
    fn key(&self) -> u64 {
        u64::from(self.layout.raw())
    }
    fn next(&self) -> u32 {
        self.next
    }
    fn set_next(&mut self, next: u32) {
        self.next = next;
    }
    fn forget(&mut self) {
        AccessorFieldCache::forget(self);
    }
}

impl MruPool for Vec<AccessorFieldCache> {
    type Entry = AccessorFieldCache;
    fn entry(&self, index: u32) -> &AccessorFieldCache {
        &self[index as usize]
    }
    fn entry_mut(&mut self, index: u32) -> &mut AccessorFieldCache {
        &mut self[index as usize]
    }
    fn push(&mut self, entry: AccessorFieldCache) -> u32 {
        Vec::push(self, entry);
        (self.len() - 1) as u32
    }
}

impl MruEntry for InheritedFieldCache {
    // An entry stands for a receiver shape under one prototype (`InheritedFieldCache::prototype`).
    fn key(&self) -> u64 {
        u64::from(self.receiver) << u32::BITS | u64::from(self.prototype.bits())
    }
    fn next(&self) -> u32 {
        self.next
    }
    fn set_next(&mut self, next: u32) {
        self.next = next;
    }
    fn forget(&mut self) {
        InheritedFieldCache::forget(self);
    }
}

impl MruPool for Vec<InheritedFieldCache> {
    type Entry = InheritedFieldCache;
    fn entry(&self, index: u32) -> &InheritedFieldCache {
        &self[index as usize]
    }
    fn entry_mut(&mut self, index: u32) -> &mut InheritedFieldCache {
        &mut self[index as usize]
    }
    fn push(&mut self, entry: InheritedFieldCache) -> u32 {
        Vec::push(self, entry);
        (self.len() - 1) as u32
    }
}
