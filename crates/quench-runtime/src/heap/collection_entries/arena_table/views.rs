//! The read and write views of a Map's or Set's entries: the arenas and the record naming their
//! runs. `EntriesView` reads; `EntriesViewMut` writes, and its `into_entries` hands the record
//! back to the owner, which stores it.

use super::super::{
    Compaction, HOLE, MIN_COMPACTED_HOLES, folded_hash, index, slot_count,
};
use super::{ArenaEntry, CollectionArenas, CollectionReader, run_of_mut, write_hole};
use quench_facts::collection::ArenaEntries;
use crate::value::Value;
use std::marker::PhantomData;

/// A Map's or Set's entries read in place: the arenas and the record naming their runs.
pub struct EntriesView<'a, T> {
    arenas: CollectionReader,
    entries: ArenaEntries,
    of: PhantomData<T>,
    /// The arenas the snapshot was taken from, so the view does not outlive a borrow of them.
    borrowed: PhantomData<&'a CollectionArenas>,
}

impl<'a, T: ArenaEntry> EntriesView<'a, T> {
    pub(crate) fn new(arenas: &'a CollectionArenas, entries: ArenaEntries) -> Self {
        Self::from_reader(arenas.reader(), entries)
    }

    /// The view over a snapshot of the arenas (a round's workers read entries this way).
    pub(crate) fn from_reader(arenas: CollectionReader, entries: ArenaEntries) -> Self {
        Self { arenas, entries, of: PhantomData, borrowed: PhantomData }
    }

    /// The number of live entries.
    pub(crate) fn len(&self) -> usize {
        self.entries.live_count()
    }

    /// The entry at `slot`, if it is live.
    #[cfg(test)]
    pub(crate) fn get(&self, slot: usize) -> Option<T> {
        let entries = &self.entries;
        if slot >= entries.len as usize {
            return None;
        }
        let entry = T::at(&self.arenas, entries, slot);
        (entry.key() != HOLE).then_some(entry)
    }

    /// The live entries in insertion order.
    pub fn iter(&self) -> impl Iterator<Item = T> + '_ {
        let (arenas, entries) = (self.arenas, self.entries);
        (entries.head as usize..entries.len as usize)
            .map(move |slot| T::at(&arenas, &entries, slot))
            .filter(|entry| entry.key() != HOLE)
    }

    pub(crate) fn to_vec(&self) -> Vec<T> {
        self.iter().collect()
    }

    /// The first live entry at or after `slot`, with its slot.
    pub(crate) fn next_live(&self, slot: usize) -> Option<(usize, T)> {
        let entries = self.entries;
        let arenas = self.arenas;
        let start = slot.max(entries.head as usize);
        let offset = arenas
            .key_run(&entries)
            .get(start..entries.len as usize)?
            .iter()
            .position(|&key| key != HOLE)?;
        let found = start + offset;
        Some((found, T::at(&arenas, &entries, found)))
    }

    /// The slot of the entry whose key is `key` or one `same` accepts. `key_hash` is `key`'s
    /// hash, under which SameValueZero-equal keys agree (`EntriesView::position`).
    pub(crate) fn position(
        &self,
        key: Value,
        key_hash: u64,
        same: impl Fn(Value) -> bool,
    ) -> Option<usize> {
        let hash = folded_hash(key_hash);
        let entries = &self.entries;
        let arenas = self.arenas;
        let keys = arenas.key_run(entries);
        let matches = |slot: usize| {
            let candidate = keys[slot];
            candidate == key || (candidate != HOLE && same(candidate))
        };
        if entries.buckets == 0 {
            let hashes = &arenas.hash_run(entries)[..entries.len as usize];
            hashes
                .iter()
                .enumerate()
                .find(|&(slot, &slot_hash)| slot_hash == hash && matches(slot))
                .map(|(slot, _)| slot)
        } else {
            index::lookup(
                arenas.tag_run(entries),
                arenas.slot_run(entries),
                hash,
                matches,
            )
        }
    }
}

impl EntriesView<'_, (Value, Value)> {
    /// The value of the live Map entry at `slot`.
    pub(crate) fn value_at(&self, slot: usize) -> Value {
        self.arenas.value_run(&self.entries)[slot]
    }
}

/// A Map's or Set's entries written in place. The record it holds is the entries' state after
/// the writes: `into_entries` hands it back to the owner.
pub struct EntriesViewMut<'a, T> {
    pub(super) arenas: &'a mut CollectionArenas,
    pub(super) entries: ArenaEntries,
    of: PhantomData<T>,
}

impl<'a, T: ArenaEntry> EntriesViewMut<'a, T> {
    pub(crate) fn new(arenas: &'a mut CollectionArenas, entries: ArenaEntries) -> Self {
        Self {
            arenas,
            entries,
            of: PhantomData,
        }
    }

    /// The record after the writes.
    pub(crate) fn into_entries(self) -> ArenaEntries {
        self.entries
    }

    /// A read-only view of the entries as they are now.
    #[cfg(test)]
    pub(crate) fn view(&self) -> EntriesView<'_, T> {
        EntriesView::new(&*self.arenas, self.entries)
    }

    /// Entries with distinct keys, each with its key's hash (`EntriesViewMut::from_hashed`).
    pub(crate) fn from_hashed(
        arenas: &'a mut CollectionArenas,
        entries: impl IntoIterator<Item = (T, u64)>,
    ) -> ArenaEntries {
        let mut view = Self::new(arenas, ArenaEntries::default());
        for (entry, hash) in entries {
            view.push(entry, hash);
        }
        view.into_entries()
    }

    /// Appends an entry whose key is absent; `key_hash` is its key's hash.
    pub(crate) fn push(&mut self, entry: T, key_hash: u64) {
        if self.entries.len == self.entries.capacity {
            self.grow();
        }
        let slot = self.entries.len as usize;
        entry.store(&mut *self.arenas, &self.entries, slot);
        let hashes = run_of_mut(
            &mut self.arenas.hashes,
            self.entries.hashes,
            self.entries.capacity,
        );
        hashes[slot] = folded_hash(key_hash);
        self.entries.len += 1;
        self.entries.live += 1;
        self.index_push();
    }

    /// Deletes the live entry at `slot`, leaving a hole the index skips. Returns the compaction
    /// it triggered, as `EntriesViewMut::remove` does.
    pub(crate) fn remove(&mut self, slot: usize) -> Option<Compaction> {
        write_hole(&mut *self.arenas, &self.entries, slot);
        self.entries.live -= 1;
        if slot == self.entries.head as usize {
            let leading = self.leading_holes(slot);
            self.entries.head += slot_count(leading);
        }
        let holes = (self.entries.len - self.entries.live) as usize;
        let live = self.entries.live as usize;
        let compacts = self.entries.walks == 0 && holes >= MIN_COMPACTED_HOLES && holes > live;
        compacts.then(|| self.compact())
    }

    /// Empties the entries. During a walk the slots become holes instead, so entries added
    /// later still follow the walk's position.
    pub(crate) fn clear(&mut self) {
        if self.entries.walks == 0 {
            self.entries.len = 0;
            self.rebuild_index();
        } else {
            for slot in 0..self.entries.len as usize {
                write_hole(&mut *self.arenas, &self.entries, slot);
            }
        }
        self.entries.live = 0;
        self.entries.head = self.entries.len;
    }

    /// The live entries as a new record: slots and hashes copied as they are, no key hashed
    /// again, and no walk carried over. The record this view holds is unchanged.
    pub(crate) fn duplicate(&mut self) -> ArenaEntries {
        let source = self.entries;
        let live: Vec<(T, u32)> = {
            let arenas = self.arenas.reader();
            (source.head as usize..source.len as usize)
                .filter_map(|slot| {
                    let entry = T::at(&arenas, &source, slot);
                    (entry.key() != HOLE).then_some((entry, arenas.hash_run(&source)[slot]))
                })
                .collect()
        };
        let mut copy = EntriesViewMut::<T>::new(&mut *self.arenas, ArenaEntries::default());
        if !live.is_empty() {
            copy.reallocate(slot_count(live.len()));
        }
        for (entry, hash) in live {
            copy.push(entry, u64::from(hash));
        }
        copy.into_entries()
    }

    /// The holes from `slot` on, before the first live entry.
    fn leading_holes(&self, slot: usize) -> usize {
        let entries = self.entries;
        self.arenas.key_run(&entries)[slot..entries.len as usize]
            .iter()
            .take_while(|&&key| key == HOLE)
            .count()
    }
}

impl EntriesViewMut<'_, (Value, Value)> {
    /// Replaces the value of the live Map entry at `slot`, keeping its key.
    pub(crate) fn set_value(&mut self, slot: usize, value: Value) {
        let values = run_of_mut(
            &mut self.arenas.values,
            self.entries.values,
            self.entries.capacity,
        );
        values[slot] = value;
    }
}
