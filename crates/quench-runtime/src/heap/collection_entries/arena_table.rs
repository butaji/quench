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
use crate::heap::side_arena::{ArenaId, ArenaReader, NO_PART, Relocatable, SideArena};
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
            iterators: self.iterators.reader(),
        }
    }

    fn key_run(&self, entries: &ArenaEntries) -> &[Value] {
        run_of(&self.keys, entries.keys, entries.capacity)
    }

    fn value_run(&self, entries: &ArenaEntries) -> &[Value] {
        run_of(&self.values, entries.values, entries.capacity)
    }

    fn hash_run(&self, entries: &ArenaEntries) -> &[u32] {
        run_of(&self.hashes, entries.hashes, entries.capacity)
    }

    fn tag_run(&self, entries: &ArenaEntries) -> &[u8] {
        run_of(&self.tags, entries.index_tags, entries.buckets)
    }

    fn slot_run(&self, entries: &ArenaEntries) -> &[u32] {
        run_of(&self.slots, entries.index_slots, entries.buckets)
    }

    fn iterator_run(&self, entries: &ArenaEntries) -> &[Value] {
        run_of(
            &self.iterators,
            entries.iterators,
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
    iterators: ArenaReader<Value>,
}

impl CollectionReader {
    pub(crate) fn key_run(&self, entries: &ArenaEntries) -> &[Value] {
        read_run(&self.keys, entries.keys, entries.capacity)
    }

    pub(crate) fn value_run(&self, entries: &ArenaEntries) -> &[Value] {
        read_run(&self.values, entries.values, entries.capacity)
    }

    pub(crate) fn hash_run(&self, entries: &ArenaEntries) -> &[u32] {
        read_run(&self.hashes, entries.hashes, entries.capacity)
    }

    pub(crate) fn tag_run(&self, entries: &ArenaEntries) -> &[u8] {
        read_run(&self.tags, entries.index_tags, entries.buckets)
    }

    pub(crate) fn slot_run(&self, entries: &ArenaEntries) -> &[u32] {
        read_run(&self.slots, entries.index_slots, entries.buckets)
    }

    pub(crate) fn iterator_run(&self, entries: &ArenaEntries) -> &[Value] {
        read_run(&self.iterators, entries.iterators, entries.iterator_capacity)
    }
}

/// The run `raw` names in a snapshot, `len` elements; empty where no run is held.
fn read_run<T: Relocatable>(reader: &ArenaReader<T>, raw: u32, len: u32) -> &[T] {
    match ArenaId::from_raw(raw) {
        Some(id) => reader.run(id, len),
        None => &[],
    }
}

impl Default for CollectionArenas {
    fn default() -> Self {
        Self::new().expect("the system reserves the collection arenas")
    }
}

/// A Map's or Set's entries as a record of run ids and counts. A run id is `NO_PART` where no
/// run is held: a Set holds no values, and empty entries hold no runs.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct ArenaEntries {
    keys: u32,
    values: u32,
    hashes: u32,
    index_tags: u32,
    index_slots: u32,
    iterators: u32,
    /// Slots each slot run holds.
    capacity: u32,
    /// Slots in use, holes included.
    len: u32,
    /// Live entries.
    live: u32,
    /// No live entry sits before this slot.
    head: u32,
    /// Active walks; compaction waits for them to end.
    walks: u32,
    /// Buckets of the key index, which its tag and slot runs hold; 0 where there is no index.
    buckets: u32,
    /// Iterators registered, and the slots of the iterator run.
    iterator_count: u32,
    iterator_capacity: u32,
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

/// Returns the run `raw` names, `len` elements, to `arena` for reuse; nothing for `NO_PART`.
fn release_run<T: Relocatable>(arena: &mut SideArena<T>, raw: u32, len: u32) {
    if let Some(id) = ArenaId::from_raw(raw) {
        arena.release(id, len);
    }
}

/// The run `raw` names in `arena`, `len` elements; empty where no run is held.
fn run_of<T: Relocatable>(arena: &SideArena<T>, raw: u32, len: u32) -> &[T] {
    match ArenaId::from_raw(raw) {
        Some(id) => arena.run(id, len),
        None => &[],
    }
}

fn run_of_mut<T: Relocatable>(arena: &mut SideArena<T>, raw: u32, len: u32) -> &mut [T] {
    match ArenaId::from_raw(raw) {
        Some(id) => arena.run_mut(id, len),
        None => &mut [],
    }
}

impl ArenaEntries {
    /// The number of live entries.
    pub(crate) fn live_count(&self) -> usize {
        self.live as usize
    }

    /// Whether a walk holds slot positions, which a snapshot refuses.
    pub(crate) fn is_walked(&self) -> bool {
        self.walks != 0
    }

    /// Starts a walk that holds slot positions; pair with `end_walk`.
    pub(crate) fn begin_walk(&mut self) {
        self.walks += 1;
    }

    pub(crate) fn end_walk(&mut self) {
        self.walks = self
            .walks
            .checked_sub(1)
            .expect("a walk ends after it began");
    }

    /// The arena bytes the entries own, which allocation and live weight charge
    /// (`Cell::payload_bytes`).
    pub(crate) fn payload_bytes(&self) -> usize {
        let value_bytes = if self.values == NO_PART {
            0
        } else {
            size_of::<Value>()
        };
        let slot_bytes = size_of::<Value>() + value_bytes + size_of::<u32>();
        self.capacity as usize * slot_bytes + index::bytes_of(self.buckets as usize)
    }

    /// Returns every run this record holds to its arenas, for the record's sweep or for a copy
    /// it is replaced by. The record is not used afterwards.
    pub(crate) fn release(&self, arenas: &mut CollectionArenas) {
        release_run(&mut arenas.keys, self.keys, self.capacity);
        release_run(&mut arenas.values, self.values, self.capacity);
        release_run(&mut arenas.hashes, self.hashes, self.capacity);
        release_run(&mut arenas.tags, self.index_tags, self.buckets);
        release_run(&mut arenas.slots, self.index_slots, self.buckets);
        release_run(
            &mut arenas.iterators,
            self.iterators,
            self.iterator_capacity,
        );
    }

    /// The record's words, in declaration order.
    pub(crate) fn words(&self) -> [u32; RECORD_WORDS] {
        [
            self.keys,
            self.values,
            self.hashes,
            self.index_tags,
            self.index_slots,
            self.iterators,
            self.capacity,
            self.len,
            self.live,
            self.head,
            self.walks,
            self.buckets,
            self.iterator_count,
            self.iterator_capacity,
        ]
    }

    /// The record `words` gave.
    pub(crate) fn from_words(words: [u32; RECORD_WORDS]) -> Self {
        let [
            keys,
            values,
            hashes,
            index_tags,
            index_slots,
            iterators,
            capacity,
            len,
            live,
            head,
            walks,
            buckets,
            iterator_count,
            iterator_capacity,
        ] = words;
        Self {
            keys,
            values,
            hashes,
            index_tags,
            index_slots,
            iterators,
            capacity,
            len,
            live,
            head,
            walks,
            buckets,
            iterator_count,
            iterator_capacity,
        }
    }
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
        run_of_mut(&mut arenas.keys, entries.keys, entries.capacity)[slot] = self;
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
        run_of_mut(&mut arenas.keys, entries.keys, entries.capacity)[slot] = key;
        run_of_mut(&mut arenas.values, entries.values, entries.capacity)[slot] = value;
    }
}

/// Writes a hole at `slot`: the deleted key, and an undefined value where the entries hold values.
fn write_hole(arenas: &mut CollectionArenas, entries: &ArenaEntries, slot: usize) {
    run_of_mut(&mut arenas.keys, entries.keys, entries.capacity)[slot] = HOLE;
    let values = run_of_mut(&mut arenas.values, entries.values, entries.capacity);
    if let Some(value) = values.get_mut(slot) {
        *value = Value::UNDEFINED;
    }
}
