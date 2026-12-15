//! A Map's or Set's entries as the record names them: its run ids, counts and walks. The record's arena
//! methods that touch the heap's arenas live with the heap (`heap::collection_entries`).

/// A Map's or Set's entries as a record of run ids and counts. A run id is `NO_PART` where no
/// run is held: a Set holds no values, and empty entries hold no runs.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct ArenaEntries {
    pub keys: u32,
    pub values: u32,
    pub hashes: u32,
    pub index_tags: u32,
    pub index_slots: u32,
    pub iterators: u32,
    /// Slots each slot run holds.
    pub capacity: u32,
    /// Slots in use, holes included.
    pub len: u32,
    /// Live entries.
    pub live: u32,
    /// No live entry sits before this slot.
    pub head: u32,
    /// Active walks; compaction waits for them to end.
    pub walks: u32,
    /// Buckets of the key index, which its tag and slot runs hold; 0 where there is no index.
    pub buckets: u32,
    /// Iterators registered, and the slots of the iterator run.
    pub iterator_count: u32,
    pub iterator_capacity: u32,
}

impl ArenaEntries {
    /// The number of live entries.
    pub fn live_count(&self) -> usize {
        self.live as usize
    }

    /// Whether a walk holds slot positions, which a snapshot refuses.
    pub fn is_walked(&self) -> bool {
        self.walks != 0
    }

    /// Starts a walk that holds slot positions; pair with `end_walk`.
    pub fn begin_walk(&mut self) {
        self.walks += 1;
    }

    pub fn end_walk(&mut self) {
        self.walks = self
            .walks
            .checked_sub(1)
            .expect("a walk ends after it began");
    }
}
