//! A Map's or Set's entries held in side arenas (`side_arena::SideArena`) instead of an owned
//! block. The record `ArenaEntries` names each run by its raw id and holds the counts, so it has
//! no process address and a startup image keeps it verbatim. The runs are the keys, the Map
//! values (a Set has none), the folded hashes, the key index's tags and slots, and the registered
//! iterators. The views read and write the runs; `layout` holds the growth, index upkeep and
//! compaction that move entries into new runs.

mod layout;
mod views;

pub(crate) use views::{EntriesView, EntriesViewMut};

use super::{CollectionEntry, HOLE, index};
use quench_facts::collection::ArenaEntries;
use crate::heap::side_arena::{ArenaReader, NO_PART, Relocatable, SideArena, default_from_new};
use crate::heap::{ArenaImage, ArenaKind};
use crate::value::Value;

/// The side arenas holding every collection's entries, one per kind of run.
pub(crate) struct CollectionArenas {
    /// Each slot's key; a hole holds `HOLE`.
    keys: SideArena<Value>,
    /// Each slot's Map value; a Set's entries hold none.
    values: SideArena<Value>,
    /// Each slot's folded key hash.
    hashes: SideArena<u32>,
    /// The key index's bucket tags.
    tags: SideArena<u8>,
    /// The key index's bucket slots.
    slots: SideArena<u32>,
    /// The iterators registered with each collection.
    iterators: SideArena<Value>,
}

impl CollectionArenas {
    /// Six arenas, or `None` where the system refuses one's reservation.
    pub(crate) fn new() -> Option<Self> {
        Some(Self {
            keys: SideArena::new()?,
            values: SideArena::new()?,
            hashes: SideArena::new()?,
            tags: SideArena::new()?,
            slots: SideArena::new()?,
            iterators: SideArena::new()?,
        })
    }

    /// Every arena with its kind, for the snapshot writer.
    pub(crate) fn kinds(&self) -> [(ArenaKind, &dyn ArenaImage); 6] {
        let arenas: [(ArenaKind, &dyn ArenaImage); 6] = [
            (ArenaKind::CollectionKeys, &self.keys),
            (ArenaKind::CollectionValues, &self.values),
            (ArenaKind::CollectionHashes, &self.hashes),
            (ArenaKind::CollectionIndexTags, &self.tags),
            (ArenaKind::CollectionIndexSlots, &self.slots),
            (ArenaKind::CollectionIterators, &self.iterators),
        ];
        arenas
    }

    /// Every arena with its kind, for a restore to map sections into.
    pub(crate) fn kinds_mut(&mut self) -> [(ArenaKind, &mut dyn ArenaImage); 6] {
        let arenas: [(ArenaKind, &mut dyn ArenaImage); 6] = [
            (ArenaKind::CollectionKeys, &mut self.keys),
            (ArenaKind::CollectionValues, &mut self.values),
            (ArenaKind::CollectionHashes, &mut self.hashes),
            (ArenaKind::CollectionIndexTags, &mut self.tags),
            (ArenaKind::CollectionIndexSlots, &mut self.slots),
            (ArenaKind::CollectionIterators, &mut self.iterators),
        ];
        arenas
    }

    /// Read-only snapshots of every arena, for a round's workers and the entries views.
    pub(crate) fn reader(&self) -> CollectionReader {
        CollectionReader {
            keys: self.keys.reader(),
            values: self.values.reader(),
            hashes: self.hashes.reader(),
            tags: self.tags.reader(),
            slots: self.slots.reader(),
        }
    }

    fn key_run(&self, entries: &ArenaEntries) -> &[Value] {
        self.keys.run_raw(entries.keys, entries.capacity)
    }

    fn hash_run(&self, entries: &ArenaEntries) -> &[u32] {
        self.hashes.run_raw(entries.hashes, entries.capacity)
    }

    fn iterator_run(&self, entries: &ArenaEntries) -> &[Value] {
        self.iterators.run_raw(entries.iterators,
            entries.iterator_capacity,
        )
    }
}

/// Read-only snapshots of the six collection arenas, as a round's workers read a Map's or Set's
/// runs. Its runs are read as `CollectionArenas` reads them.
#[derive(Clone, Copy)]
pub(crate) struct CollectionReader {
    keys: ArenaReader<Value>,
    values: ArenaReader<Value>,
    hashes: ArenaReader<u32>,
    tags: ArenaReader<u8>,
    slots: ArenaReader<u32>,
}

impl CollectionReader {
    pub(crate) fn key_run(&self, entries: &ArenaEntries) -> &[Value] {
        self.keys.run_raw(entries.keys, entries.capacity)
    }

    pub(crate) fn value_run(&self, entries: &ArenaEntries) -> &[Value] {
        self.values.run_raw(entries.values, entries.capacity)
    }

    pub(crate) fn hash_run(&self, entries: &ArenaEntries) -> &[u32] {
        self.hashes.run_raw(entries.hashes, entries.capacity)
    }

    pub(crate) fn tag_run(&self, entries: &ArenaEntries) -> &[u8] {
        self.tags.run_raw(entries.index_tags, entries.buckets)
    }

    pub(crate) fn slot_run(&self, entries: &ArenaEntries) -> &[u32] {
        self.slots.run_raw(entries.index_slots, entries.buckets)
    }

}

default_from_new! {
    CollectionArenas => "the system reserves the collection arenas",
}


/// The record's words, in declaration order: what a snapshot writes.
pub(crate) const RECORD_WORDS: usize = 14;

const _: () = assert!(size_of::<ArenaEntries>() == RECORD_WORDS * size_of::<u32>());

// SAFETY: an `ArenaEntries` holds only run ids and counts, which are integers; no address.
unsafe impl Relocatable for ArenaEntries {}

/// Allocates a run of `len` elements in `arena`, returning its raw id.
fn alloc_run<T: Relocatable>(arena: &mut SideArena<T>, len: u32) -> u32 {
    arena
        .alloc(len)
        .expect("a collection's run fits its side arena")
        .raw()
}

/// The arena bytes the entries own, which allocation and live weight charge
/// (`Cell::payload_bytes`).
pub(crate) fn payload_bytes_of(entries: &ArenaEntries) -> usize {
    let value_bytes = if entries.values == NO_PART {
        0
    } else {
        size_of::<Value>()
    };
    let slot_bytes = size_of::<Value>() + value_bytes + size_of::<u32>();
    entries.capacity as usize * slot_bytes + index::bytes_of(entries.buckets as usize)
}

/// Returns every run this record holds to its arenas, for the record's sweep or for a copy
/// it is replaced by. The record is not used afterwards.
pub(crate) fn release_entries(entries: &ArenaEntries, arenas: &mut CollectionArenas) {
    arenas.keys.release_raw(entries.keys, entries.capacity);
    arenas.values.release_raw(entries.values, entries.capacity);
    arenas.hashes.release_raw(entries.hashes, entries.capacity);
    arenas.tags.release_raw(entries.index_tags, entries.buckets);
    arenas.slots.release_raw(entries.index_slots, entries.buckets);
    arenas.iterators.release_raw(entries.iterators,
        entries.iterator_capacity,
    );
}

/// An entry an arena holds: a Set's key alone, or a Map's key with its value in a second run.
pub(crate) trait ArenaEntry: CollectionEntry {
    /// Whether the entry keeps values in their own run (a Map's does).
    const HAS_VALUES: bool;
    /// The entry at `slot`, below the slots in use.
    fn at(arenas: &CollectionReader, entries: &ArenaEntries, slot: usize) -> Self;
    /// Writes the entry at `slot`.
    fn store(self, arenas: &mut CollectionArenas, entries: &ArenaEntries, slot: usize);
}

impl ArenaEntry for Value {
    const HAS_VALUES: bool = false;

    fn at(arenas: &CollectionReader, entries: &ArenaEntries, slot: usize) -> Self {
        arenas.key_run(entries)[slot]
    }

    fn store(self, arenas: &mut CollectionArenas, entries: &ArenaEntries, slot: usize) {
        arenas.keys.run_raw_mut(entries.keys, entries.capacity)[slot] = self;
    }
}

impl ArenaEntry for (Value, Value) {
    const HAS_VALUES: bool = true;

    fn at(arenas: &CollectionReader, entries: &ArenaEntries, slot: usize) -> Self {
        (
            arenas.key_run(entries)[slot],
            arenas.value_run(entries)[slot],
        )
    }

    fn store(self, arenas: &mut CollectionArenas, entries: &ArenaEntries, slot: usize) {
        let (key, value) = self;
        arenas.keys.run_raw_mut(entries.keys, entries.capacity)[slot] = key;
        arenas.values.run_raw_mut(entries.values, entries.capacity)[slot] = value;
    }
}

/// Writes a hole at `slot`: the deleted key, and an undefined value where the entries hold values.
fn write_hole(arenas: &mut CollectionArenas, entries: &ArenaEntries, slot: usize) {
    arenas.keys.run_raw_mut(entries.keys, entries.capacity)[slot] = HOLE;
    let values = arenas.values.run_raw_mut(entries.values, entries.capacity);
    if let Some(value) = values.get_mut(slot) {
        *value = Value::UNDEFINED;
    }
}
