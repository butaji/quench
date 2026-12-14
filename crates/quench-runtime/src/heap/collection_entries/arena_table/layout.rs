//! The run layout of a Map's or Set's entries: growth into new runs, the key index's build and
//! upkeep, compaction, and the registered iterators. Every change to which runs an entry holds
//! goes through here.

use super::super::{Compaction, HOLE, LINEAR_SCAN_ENTRIES, index, slot_count};
use super::{
    ArenaEntries, ArenaEntry, CollectionArenas, EntriesViewMut, alloc_run, release_run, run_of,
    run_of_mut,
};
use crate::heap::growth::{GrowthPolicy, grown_capacity};
use crate::heap::side_arena::{NO_PART, Relocatable, SideArena};
use crate::value::Value;

/// The fewest slots a slot run allocates when it first grows.
const SLOT_MINIMUM_CAPACITY: usize = 2;
/// The fewest iterators an iterator run allocates when it first grows.
const ITERATOR_MINIMUM_CAPACITY: usize = 2;

/// Moves the first `len` elements of the run `old` (of `old_len`) to a new run of `capacity`,
/// then releases `old`. Returns the new run's id.
fn regrow<T: Relocatable>(
    arena: &mut SideArena<T>,
    old: u32,
    old_len: u32,
    capacity: u32,
    len: u32,
) -> u32 {
    let new = alloc_run(arena, capacity);
    let from = run_of(arena, old, old_len)[..len as usize].as_ptr();
    let to = run_of_mut(arena, new, capacity)[..len as usize].as_mut_ptr();
    // SAFETY: `old` and `new` are distinct runs of `arena`, each holding at least `len` values,
    // and no reallocation happens between taking the pointers and the copy. A relocatable value
    // is plain words, so the bits move whole, and `release_run` then frees the old run unread.
    unsafe { std::ptr::copy_nonoverlapping(from, to, len as usize) };
    release_run(arena, old, old_len);
    new
}

impl<T: ArenaEntry> EntriesViewMut<'_, T> {
    /// Grows the slot runs past their capacity, by the doubling policy the table uses.
    pub(super) fn grow(&mut self) {
        let grown = grown_capacity(
            self.entries.capacity as usize,
            self.entries.len as usize + 1,
            GrowthPolicy::Double {
                minimum: SLOT_MINIMUM_CAPACITY,
            },
        );
        self.reallocate(slot_count(grown));
    }

    /// Moves the entries into new runs of `capacity` slots, then releases the old runs.
    pub(super) fn reallocate(&mut self, capacity: u32) {
        let old = self.entries;
        let arenas = &mut *self.arenas;
        self.entries.keys = regrow(&mut arenas.keys, old.keys, old.capacity, capacity, old.len);
        self.entries.hashes = regrow(
            &mut arenas.hashes,
            old.hashes,
            old.capacity,
            capacity,
            old.len,
        );
        self.entries.values = if T::HAS_VALUES {
            regrow(
                &mut arenas.values,
                old.values,
                old.capacity,
                capacity,
                old.len,
            )
        } else {
            NO_PART
        };
        self.entries.capacity = capacity;
    }

    /// Indexes the slot just appended: links it into the index while the buckets have room,
    /// rebuilds the index once they do not, and builds one past `LINEAR_SCAN_ENTRIES` slots.
    pub(super) fn index_push(&mut self) {
        match (self.entries.buckets as usize, self.entries.len as usize) {
            (0, len) if len <= LINEAR_SCAN_ENTRIES => {}
            (buckets, len) if buckets != 0 && index::has_room(buckets, len) => self.link_last(),
            _ => self.rebuild_index(),
        }
    }

    /// Links the slot just appended into the index.
    fn link_last(&mut self) {
        let entries = self.entries;
        let slot = entries.len as usize - 1;
        let hash = self.arenas.hash_run(&entries)[slot];
        let arenas = &mut *self.arenas;
        index::link(
            run_of_mut(&mut arenas.tags, entries.index_tags, entries.buckets),
            run_of_mut(&mut arenas.slots, entries.index_slots, entries.buckets),
            hash,
            slot,
        );
    }

    /// Replaces the key index with one over the slots in use, in new runs; there is none while
    /// the slots are `LINEAR_SCAN_ENTRIES` or fewer. The old runs are released.
    pub(super) fn rebuild_index(&mut self) {
        let old = self.entries;
        let len = old.len as usize;
        let (index_tags, index_slots, buckets) = if len > LINEAR_SCAN_ENTRIES {
            let buckets = index::bucket_count(len);
            let (tags, slots) = self.build_index_runs(buckets);
            (tags, slots, slot_count(buckets))
        } else {
            (NO_PART, NO_PART, 0)
        };
        release_run(&mut self.arenas.tags, old.index_tags, old.buckets);
        release_run(&mut self.arenas.slots, old.index_slots, old.buckets);
        self.entries.index_tags = index_tags;
        self.entries.index_slots = index_slots;
        self.entries.buckets = buckets;
    }

    /// Allocates the tag and slot runs of an index of `buckets` buckets, filled from the slots
    /// in use.
    fn build_index_runs(&mut self, buckets: usize) -> (u32, u32) {
        let entries = self.entries;
        let runs = slot_count(buckets);
        let tags = alloc_run(&mut self.arenas.tags, runs);
        let slots = alloc_run(&mut self.arenas.slots, runs);
        let arenas = &mut *self.arenas;
        let hashes =
            &run_of(&arenas.hashes, entries.hashes, entries.capacity)[..entries.len as usize];
        index::fill(
            run_of_mut(&mut arenas.tags, tags, runs),
            run_of_mut(&mut arenas.slots, slots, runs),
            hashes,
        );
        (tags, slots)
    }

    /// Moves the live entries down over the holes and rebuilds the index, returning the
    /// renumbering the registered iterators need (`EntriesViewMut::compact`).
    pub(super) fn compact(&mut self) -> Compaction {
        let entries = self.entries;
        let len = entries.len as usize;
        let mut live_before = Vec::with_capacity(len + 1);
        let mut live = 0;
        for &key in &self.arenas.key_run(&entries)[..len] {
            live_before.push(live);
            if key != HOLE {
                live += 1;
            }
        }
        live_before.push(live);
        self.entries.len = self.retain_live();
        self.rebuild_index();
        self.entries.head = 0;
        Compaction { live_before }
    }

    /// Moves the live slots down over the holes in each run, in place. Returns the number kept.
    fn retain_live(&mut self) -> u32 {
        let entries = self.entries;
        let len = entries.len as usize;
        let keys = run_of_mut(&mut self.arenas.keys, entries.keys, entries.capacity);
        let hashes = run_of_mut(&mut self.arenas.hashes, entries.hashes, entries.capacity);
        let values = run_of_mut(&mut self.arenas.values, entries.values, entries.capacity);
        let mut kept = 0;
        for slot in 0..len {
            if keys[slot] == HOLE {
                continue;
            }
            keys[kept] = keys[slot];
            hashes[kept] = hashes[slot];
            if let Some(value) = values.get(slot).copied() {
                values[kept] = value;
            }
            kept += 1;
        }
        slot_count(kept)
    }
}

impl CollectionArenas {
    /// Registers `iterator` with the collection `entries` describes, growing its run as needed.
    /// Returns how many are registered.
    pub(crate) fn register_iterator(
        &mut self,
        entries: &mut ArenaEntries,
        iterator: Value,
    ) -> usize {
        if entries.iterator_count == entries.iterator_capacity {
            let grown = grown_capacity(
                entries.iterator_capacity as usize,
                entries.iterator_count as usize + 1,
                GrowthPolicy::Double {
                    minimum: ITERATOR_MINIMUM_CAPACITY,
                },
            );
            let capacity = slot_count(grown);
            entries.iterators = regrow(
                &mut self.iterators,
                entries.iterators,
                entries.iterator_capacity,
                capacity,
                entries.iterator_count,
            );
            entries.iterator_capacity = capacity;
        }
        let slot = entries.iterator_count as usize;
        run_of_mut(
            &mut self.iterators,
            entries.iterators,
            entries.iterator_capacity,
        )[slot] = iterator;
        entries.iterator_count += 1;
        entries.iterator_count as usize
    }

    /// The registered iterators, which the caller renumbers or resets and registers again. The
    /// iterator run is released.
    pub(crate) fn take_iterators(&mut self, entries: &mut ArenaEntries) -> Vec<Value> {
        let taken = self.iterator_run(entries)[..entries.iterator_count as usize].to_vec();
        release_run(
            &mut self.iterators,
            entries.iterators,
            entries.iterator_capacity,
        );
        entries.iterators = NO_PART;
        entries.iterator_count = 0;
        entries.iterator_capacity = 0;
        taken
    }
}
