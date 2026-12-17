//! Sweeping a record space: freeing unmarked records and visiting the survivors.

use super::*;

pub(in crate::heap) enum RecordSweep<'a, T> {
    Keep(RecordId, &'a T),
    Dead(RecordId, T),
}

/// A sweep's two callbacks (`RecordSpace::sweep_disposing`): what frees a dead record in
/// place, and what it shows the records left to drop and its survivors.
struct Sweeper<'v, D, V> {
    dispose: D,
    visit: &'v mut V,
}

/// Calls `visit` with the record id of each set bit of `bits`, lowest first: `base` plus the bit's
/// position.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn for_each_set_id(base: RecordId, mut bits: u64, mut visit: impl FnMut(RecordId)) {
    while bits != 0 {
        visit(base + bits.trailing_zeros());
        bits &= bits - 1;
    }
}

impl<T, const CAPACITY: usize, const HOLE: usize> RecordSpace<T, CAPACITY, HOLE> {
    /// Frees the occupied record `id` now, as `sweep` frees a dead one: its mark and occupancy cleared, and `dispose`
    /// run on it; the record is dropped where `dispose` answers `true`, else forgotten. The next claim scans down from
    /// `next_id`, so the id is reusable. `false`, with nothing done, where `id` is not an occupied record.
    pub(in crate::heap) fn release_occupied(
        &mut self,
        id: RecordId,
        dispose: impl FnOnce(RecordId, &T) -> bool,
    ) -> bool {
        let (block_index, record_index) = Self::split_id(id);
        let Some(block) = self.blocks.get_mut(block_index) else {
            return false;
        };
        if !block.is_occupied(record_index) {
            return false;
        }
        let word = record_index / OCCUPANCY_WORD_BITS;
        let mask = 1_u64 << (record_index % OCCUPANCY_WORD_BITS);
        *block.marked[word].get_mut() &= !mask;
        block.occupied[word] &= !mask;
        // A freed record leaves the barrier's log too, so no later sweep visits the id once it is reused.
        if let Some(logs) = &mut self.logs {
            logs.remembered.retain(|&logged| logged != id);
        }
        // SAFETY: the occupied bit proved initialization, and clearing it transferred the record to this release.
        let record = unsafe { (*self.base().add(id as usize)).assume_init_read() };
        self.live -= 1;
        self.free_cursor = self.next_id;
        if dispose(id, &record) {
            drop(record);
        } else {
            std::mem::forget(record);
        }
        true
    }

    /// Frees every occupied, unmarked record through `visit`. Marked records survive and keep
    /// their mark bit, which makes them old for the next minor collection; they reach `visit`
    /// only when the sweep asks for them (`visit_live`): every one in a full sweep, the young
    /// ones (newborn or aged, `prepare_minor`) in a minor one. A full sweep visits every word; a
    /// minor one only the words young records can occupy (`young_word_bases`) and the aged
    /// ones, so it pays for its allocation, not for the old records it keeps. Under `age`
    /// `PromotionAge::Second` a minor sweep ages its newborn survivors instead and promotes its
    /// aged ones (`sweep_aging_word`). Every minor sweep frees or promotes the aged records
    /// it finds, whatever its age, so the age may change between collections.
    pub(in crate::heap) fn sweep(
        &mut self,
        full: bool,
        age: PromotionAge,
        visit_live: bool,
        visit: impl FnMut(RecordSweep<'_, T>),
    ) -> (usize, usize) {
        self.sweep_disposing(full, age, visit_live, |_, _| true, visit)
    }

    /// `sweep`, which first hands each dead record in place to `dispose`, which frees what it
    /// owns and answers whether anything is left for its drop: a record it answers `false`
    /// for is forgotten, neither moved out of the space nor dropped, nor shown to `visit`.
    pub(in crate::heap) fn sweep_disposing(
        &mut self,
        full: bool,
        age: PromotionAge,
        visit_live: bool,
        dispose: impl FnMut(RecordId, &T) -> bool,
        mut visit: impl FnMut(RecordSweep<'_, T>),
    ) -> (usize, usize) {
        // The sweep frees each occupied, unmarked record: an unallocated run id is not a record.
        self.retire_cursor();
        let mut visit = Sweeper {
            dispose,
            visit: &mut visit,
        };
        let (live_count, freed_count) = if full {
            self.sweep_full_blocks(visit_live, &mut visit)
        } else if age.ages() {
            let freed = self.sweep_minor_aging_words(visit_live, &mut visit);
            (self.live - freed, freed)
        } else {
            let freed = self.sweep_minor_young_words(visit_live, &mut visit);
            (self.live - freed, freed)
        };
        self.live = live_count;
        self.young_floor = self.next_id;
        if let Some(logs) = &mut self.logs {
            logs.young_words.clear();
        }
        self.free_cursor = if live_count < self.next_id as usize {
            self.next_id
        } else {
            0
        };
        self.free_word = 0;
        #[cfg(debug_assertions)]
        self.debug_assert_swept();
        (live_count, freed_count)
    }

    /// `sweep_disposing` of a full collection: every word of every block. Returns the live and
    /// freed counts.
    fn sweep_full_blocks(
        &mut self,
        visit_live: bool,
        visit: &mut Sweeper<impl FnMut(RecordId, &T) -> bool, impl FnMut(RecordSweep<'_, T>)>,
    ) -> (usize, usize) {
        debug_assert!(
            self.logs.as_ref().is_none_or(|logs| logs.aged_words.is_empty()),
            "a full collection forgets ages first"
        );
        let (mut live_count, mut freed_count) = (0, 0);
        for block_index in 0..self.blocks.len() {
            for word_index in 0..BLOCK_WORDS {
                let (live, freed) = self.sweep_word(
                    block_index,
                    word_index,
                    if visit_live { u64::MAX } else { 0 },
                    visit,
                );
                (live_count, freed_count) = (live_count + live, freed_count + freed);
            }
        }
        (live_count, freed_count)
    }

    /// `sweep_disposing` of a minor collection that ages: the words it saw newborn. Returns the
    /// records it freed.
    fn sweep_minor_aging_words(
        &mut self,
        visit_live: bool,
        visit: &mut Sweeper<impl FnMut(RecordId, &T) -> bool, impl FnMut(RecordSweep<'_, T>)>,
    ) -> usize {
        let mut freed_count = 0;
        let Some(mut logs) = self.logs.take() else { return 0 };
        let mut words = std::mem::take(&mut logs.minor_words);
        for &(base, newborn) in &words {
            freed_count += self.sweep_aging_word(&mut logs, base, newborn, visit_live, visit);
        }
        words.clear();
        logs.minor_words = words;
        self.logs = Some(logs);
        freed_count
    }

    /// `sweep_disposing` of a minor collection that does not age: the young words, and the aged
    /// words the sweep kept. Newborn records are aged here (`prepare_minor`): the young survivors
    /// are the marked aged ones, and the aged records the sweep kept are marked, so old. Returns
    /// the records it freed.
    fn sweep_minor_young_words(
        &mut self,
        visit_live: bool,
        visit: &mut Sweeper<impl FnMut(RecordId, &T) -> bool, impl FnMut(RecordSweep<'_, T>)>,
    ) -> usize {
        let mut freed_count = 0;
        let mut logs = self.logs.take();
        let young = Self::young_word_bases(
            GenerationLogs::recycled(&logs), self.young_floor, self.next_id,
        );
        let aged = logs.iter().flat_map(|logs| logs.aged_words.iter().copied());
        for base in young.chain(aged) {
            let (block_index, word_index) = Self::word_position(base);
            let young = if visit_live {
                self.blocks[block_index].aged[word_index]
            } else {
                0
            };
            freed_count += self.sweep_word(block_index, word_index, young, visit).1;
            self.blocks[block_index].aged[word_index] = 0;
        }
        if let Some(logs) = &mut logs {
            logs.aged_words.clear();
        }
        self.logs = logs;
        freed_count
    }

    /// Sweeps one occupancy word: frees its occupied, unmarked records and shows `visit` its
    /// marked ones among `shown`. Returns the live and freed counts it saw.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn sweep_word(
        &mut self,
        block_index: usize,
        word_index: usize,
        shown: u64,
        visit: &mut Sweeper<impl FnMut(RecordId, &T) -> bool, impl FnMut(RecordSweep<'_, T>)>,
    ) -> (usize, usize) {
        let records = self.base();
        let block = &mut self.blocks[block_index];
        let occupied = block.occupied[word_index];
        let marked = *block.marked[word_index].get_mut();
        debug_assert_eq!(marked & !occupied, 0);
        let dead = occupied & !marked;
        let id_base =
            (block_index * RECORDS_PER_BLOCK + word_index * OCCUPANCY_WORD_BITS) as RecordId;
        for_each_set_id(id_base, marked & shown, |id| {
            // SAFETY: a mark bit is set only for an occupied record.
            (visit.visit)(RecordSweep::Keep(id, unsafe {
                (*records.add(id as usize)).assume_init_ref()
            }));
        });
        block.occupied[word_index] = marked;
        (
            marked.count_ones() as usize,
            self.release(id_base, dead, visit),
        )
    }

    /// Sweeps one word a minor collection under `PromotionAge::Second` visits, whose `newborn`
    /// records `prepare_minor` named: the newborn and aged records the mark left unmarked die,
    /// the marked aged ones are promoted (kept marked, and listed in `promoted`), and the
    /// marked newborn ones stay young, aged and unmarked. Old records are left as they are.
    /// Not idempotent: `prepare_minor` lists each word once. Returns the freed count. Out of
    /// line, so the sweep's visitor keeps the two call sites of `sweep_word` it is inlined at.
    #[inline(never)]
    fn sweep_aging_word(
        &mut self,
        logs: &mut GenerationLogs,
        base: RecordId,
        newborn: u64,
        visit_live: bool,
        visit: &mut Sweeper<impl FnMut(RecordId, &T) -> bool, impl FnMut(RecordSweep<'_, T>)>,
    ) -> usize {
        let (block_index, word_index) = Self::word_position(base);
        let block = &mut self.blocks[block_index];
        let marked = *block.marked[word_index].get_mut();
        let aged = block.aged[word_index];
        debug_assert_eq!(newborn & aged, 0);
        let dead = (newborn | aged) & !marked;
        let promoted = aged & marked;
        logs.aged_fates.add(AgedFates {
            died: (aged & !marked).count_ones() as usize,
            promoted: promoted.count_ones() as usize,
        });
        let stays = newborn & marked;
        block.aged[word_index] = stays;
        *block.marked[word_index].get_mut() = marked & !stays;
        block.occupied[word_index] &= !dead;
        if stays != 0 {
            logs.aged_words.push(base);
        }
        let kept = if visit_live { stays | promoted } else { 0 };
        for_each_set_id(base, promoted, |id| logs.promoted.push(id));
        self.visit_kept(base, kept, visit);
        self.release(base, dead, visit)
    }

    /// Shows `visit` the kept records of the word at `base`, the bits of `kept`.
    fn visit_kept(
        &self,
        base: RecordId,
        kept: u64,
        visit: &mut Sweeper<impl FnMut(RecordId, &T) -> bool, impl FnMut(RecordSweep<'_, T>)>,
    ) {
        for_each_set_id(base, kept, |id| {
            // SAFETY: a kept record is marked or aged, so occupied.
            (visit.visit)(RecordSweep::Keep(id, unsafe {
                (*self.base().add(id as usize)).assume_init_ref()
            }));
        });
    }

    /// Hands `visit` the `dead` records of the word starting at `id_base`, whose occupancy
    /// bits the caller cleared, once its `dispose` leaves them something to drop; the others
    /// are forgotten. Returns how many there were.
    fn release(
        &mut self,
        id_base: RecordId,
        dead: u64,
        visit: &mut Sweeper<impl FnMut(RecordId, &T) -> bool, impl FnMut(RecordSweep<'_, T>)>,
    ) -> usize {
        let freed = dead.count_ones() as usize;
        for_each_set_id(id_base, dead, |id| {
            // SAFETY: the occupied bit proved initialization, and clearing it transferred the
            // record to the sweep, which forgets one disposed of and moves any other out to
            // the drop callback.
            let record = unsafe { &mut *self.base().add(id as usize) };
            if (visit.dispose)(id, unsafe { record.assume_init_ref() }) {
                (visit.visit)(RecordSweep::Dead(id, unsafe { record.assume_init_read() }));
            }
        });
        freed
    }
}
