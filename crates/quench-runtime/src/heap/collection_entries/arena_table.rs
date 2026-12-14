//! A Map's or Set's entries held in side arenas (`side_arena::SideArena`) instead of an owned
//! block. The record `ArenaEntries` names each run by its raw id and holds the counts, so it
//! has no process address and a startup image keeps it verbatim. The runs are the keys, the Map
//! values (a Set has none), the folded hashes, and the key index's tags and slots. The views
//! read and write the runs with the methods `CollectionEntries` has; `layout` holds the growth
//! and index upkeep that move entries into new runs.

mod layout;

use super::{
    CollectionEntry, Compaction, HOLE, MIN_COMPACTED_HOLES, folded_hash, index, slot_count,
};
use crate::heap::side_arena::{ArenaId, NO_PART, Relocatable, SideArena};
use crate::value::Value;

/// The side arenas holding every collection's entries, one per kind of run.
pub(crate) struct CollectionArenas {
    /// Each slot's key; a hole holds `HOLE`.
    keys: SideArena<Value>,
    /// Each slot's Map value; a Set holds none.
    values: SideArena<Value>,
    /// Each slot's folded key hash.
    hashes: SideArena<u32>,
    /// The key index's bucket tags.
    tags: SideArena<u8>,
    /// The key index's bucket slots.
    slots: SideArena<u32>,
}

impl CollectionArenas {
    /// Five arenas, or `None` where the system refuses one's reservation.
    pub(crate) fn new() -> Option<Self> {
        Some(Self {
            keys: SideArena::new()?,
            values: SideArena::new()?,
            hashes: SideArena::new()?,
            tags: SideArena::new()?,
            slots: SideArena::new()?,
        })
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
pub(crate) struct ArenaEntries {
    keys: u32,
    values: u32,
    hashes: u32,
    index_tags: u32,
    index_slots: u32,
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
}

const _: () = assert!(size_of::<ArenaEntries>() == 11 * size_of::<u32>());

// SAFETY: an `ArenaEntries` holds only run ids and counts, which are integers; no address.
unsafe impl Relocatable for ArenaEntries {}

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

/// Writes a hole at `slot`: the deleted key, and an undefined value where the entries hold values.
fn write_hole(arenas: &mut CollectionArenas, entries: &ArenaEntries, slot: usize) {
    run_of_mut(&mut arenas.keys, entries.keys, entries.capacity)[slot] = HOLE;
    let values = run_of_mut(&mut arenas.values, entries.values, entries.capacity);
    if let Some(value) = values.get_mut(slot) {
        *value = Value::UNDEFINED;
    }
}

/// An entry an arena holds: a Set's key alone, or a Map's key with its value in a second run.
pub(crate) trait ArenaEntry: CollectionEntry {
    /// Whether the entry keeps values in their own run (a Map's does).
    const HAS_VALUES: bool;
    /// The entry at `slot`, below the slots in use.
    fn at(arenas: &CollectionArenas, entries: &ArenaEntries, slot: usize) -> Self;
    /// Writes the entry at `slot`.
    fn store(self, arenas: &mut CollectionArenas, entries: &ArenaEntries, slot: usize);
}

impl ArenaEntry for Value {
    const HAS_VALUES: bool = false;

    fn at(arenas: &CollectionArenas, entries: &ArenaEntries, slot: usize) -> Self {
        arenas.key_run(entries)[slot]
    }

    fn store(self, arenas: &mut CollectionArenas, entries: &ArenaEntries, slot: usize) {
        run_of_mut(&mut arenas.keys, entries.keys, entries.capacity)[slot] = self;
    }
}

impl ArenaEntry for (Value, Value) {
    const HAS_VALUES: bool = true;

    fn at(arenas: &CollectionArenas, entries: &ArenaEntries, slot: usize) -> Self {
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

/// The reads of a Map's or Set's entries, shared by both views.
pub(crate) trait ReadEntries {
    fn arenas(&self) -> &CollectionArenas;
    fn record(&self) -> &ArenaEntries;

    /// The number of live entries.
    fn len(&self) -> usize {
        self.record().live as usize
    }

    /// The arena bytes the entries own (`CollectionEntries::payload_bytes`).
    fn payload_bytes(&self) -> usize {
        let entries = self.record();
        let value_bytes = if entries.values == NO_PART {
            0
        } else {
            size_of::<Value>()
        };
        let slot_bytes = size_of::<Value>() + value_bytes + size_of::<u32>();
        entries.capacity as usize * slot_bytes + index::bytes_of(entries.buckets as usize)
    }

    /// The entry at `slot`, if it is live.
    fn get<T: ArenaEntry>(&self, slot: usize) -> Option<T> {
        let entries = self.record();
        if slot >= entries.len as usize {
            return None;
        }
        let entry = T::at(self.arenas(), entries, slot);
        (entry.key() != HOLE).then_some(entry)
    }

    /// The live entries in insertion order.
    fn iter<T: ArenaEntry>(&self) -> impl Iterator<Item = T> + '_ {
        let (arenas, entries) = (self.arenas(), *self.record());
        (entries.head as usize..entries.len as usize)
            .map(move |slot| T::at(arenas, &entries, slot))
            .filter(|entry| entry.key() != HOLE)
    }

    fn to_vec<T: ArenaEntry>(&self) -> Vec<T> {
        self.iter::<T>().collect()
    }

    /// The first live entry at or after `slot`, with its slot.
    fn next_live<T: ArenaEntry>(&self, slot: usize) -> Option<(usize, T)> {
        let entries = *self.record();
        let arenas = self.arenas();
        let start = slot.max(entries.head as usize);
        let offset = arenas
            .key_run(&entries)
            .get(start..entries.len as usize)?
            .iter()
            .position(|&key| key != HOLE)?;
        let found = start + offset;
        Some((found, T::at(arenas, &entries, found)))
    }

    /// The slot of the entry whose key is `key` or one `same` accepts. `key_hash` is `key`'s
    /// hash, under which SameValueZero-equal keys agree (`CollectionEntries::position`).
    fn position(&self, key: Value, key_hash: u64, same: impl Fn(Value) -> bool) -> Option<usize> {
        let hash = folded_hash(key_hash);
        let entries = *self.record();
        let arenas = self.arenas();
        let keys = arenas.key_run(&entries);
        let matches = |slot: usize| {
            let candidate = keys[slot];
            candidate == key || (candidate != HOLE && same(candidate))
        };
        if entries.buckets == 0 {
            let hashes = &arenas.hash_run(&entries)[..entries.len as usize];
            hashes
                .iter()
                .enumerate()
                .find(|&(slot, &slot_hash)| slot_hash == hash && matches(slot))
                .map(|(slot, _)| slot)
        } else {
            index::lookup(
                arenas.tag_run(&entries),
                arenas.slot_run(&entries),
                hash,
                matches,
            )
        }
    }

    /// The value of the live Map entry at `slot`.
    fn value_at(&self, slot: usize) -> Value {
        self.arenas().value_run(self.record())[slot]
    }
}

/// A Map's or Set's entries read in place: the arenas and the record naming their runs.
pub(crate) struct EntriesView<'a> {
    arenas: &'a CollectionArenas,
    entries: ArenaEntries,
}

impl<'a> EntriesView<'a> {
    pub(crate) fn new(arenas: &'a CollectionArenas, entries: ArenaEntries) -> Self {
        Self { arenas, entries }
    }
}

impl ReadEntries for EntriesView<'_> {
    fn arenas(&self) -> &CollectionArenas {
        self.arenas
    }

    fn record(&self) -> &ArenaEntries {
        &self.entries
    }
}

/// A Map's or Set's entries written in place. The record it holds is the entries' state after
/// the writes: `into_entries` hands it back to the owner.
pub(crate) struct EntriesViewMut<'a> {
    arenas: &'a mut CollectionArenas,
    entries: ArenaEntries,
}

impl ReadEntries for EntriesViewMut<'_> {
    fn arenas(&self) -> &CollectionArenas {
        &*self.arenas
    }

    fn record(&self) -> &ArenaEntries {
        &self.entries
    }
}

impl<'a> EntriesViewMut<'a> {
    pub(crate) fn new(arenas: &'a mut CollectionArenas, entries: ArenaEntries) -> Self {
        Self { arenas, entries }
    }

    /// The record after the writes.
    pub(crate) fn into_entries(self) -> ArenaEntries {
        self.entries
    }

    /// Entries with distinct keys, each with its key's hash (`CollectionEntries::from_hashed`).
    pub(crate) fn from_hashed<T: ArenaEntry>(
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
    pub(crate) fn push<T: ArenaEntry>(&mut self, entry: T, key_hash: u64) {
        if self.entries.len == self.entries.capacity {
            self.grow::<T>();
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
    /// it triggered, as `CollectionEntries::remove` does.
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

    /// Replaces the value of the live Map entry at `slot`, keeping its key.
    pub(crate) fn set_value(&mut self, slot: usize, value: Value) {
        let values = run_of_mut(
            &mut self.arenas.values,
            self.entries.values,
            self.entries.capacity,
        );
        values[slot] = value;
    }

    /// Starts a walk that holds slot positions; pair with `end_walk`.
    pub(crate) fn begin_walk(&mut self) {
        self.entries.walks += 1;
    }

    pub(crate) fn end_walk(&mut self) {
        self.entries.walks = self
            .entries
            .walks
            .checked_sub(1)
            .expect("a walk ends after it began");
    }

    /// The live entries as a new record: slots and hashes copied as they are, no key hashed
    /// again, and no walk carried over.
    pub(crate) fn duplicate<T: ArenaEntry>(&mut self) -> ArenaEntries {
        let source = self.entries;
        let arenas: &CollectionArenas = &*self.arenas;
        let live: Vec<(T, u32)> = (source.head as usize..source.len as usize)
            .filter_map(|slot| {
                let entry = T::at(arenas, &source, slot);
                (entry.key() != HOLE).then_some((entry, arenas.hash_run(&source)[slot]))
            })
            .collect();
        let mut copy = EntriesViewMut::new(&mut *self.arenas, ArenaEntries::default());
        if !live.is_empty() {
            copy.reallocate::<T>(slot_count(live.len()));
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
