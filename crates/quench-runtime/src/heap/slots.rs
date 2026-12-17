use super::Slot;
use quench_stack::lazy::{Compute, Lazy};

pub(in crate::heap) const SLOTS_PER_SLAB: usize = 2_048;
const FREE_SLOT_WORD_BITS: usize = u64::BITS as usize;
pub(super) const FREE_SLOT_WORDS: usize = SLOTS_PER_SLAB.div_ceil(FREE_SLOT_WORD_BITS);

const _: () = assert!(SLOTS_PER_SLAB <= u16::MAX as usize);
const _: () = assert!(FREE_SLOT_WORDS <= u32::BITS as usize);

#[derive(Default)]
pub(super) struct FreeSlotBitmap {
    words: [u64; FREE_SLOT_WORDS],
    nonempty_words: u32,
    free_count: u16,
}

impl FreeSlotBitmap {
    pub(super) fn insert(&mut self, offset: usize) {
        debug_assert!(offset < SLOTS_PER_SLAB);
        self.insert_word(
            offset / FREE_SLOT_WORD_BITS,
            1_u64 << (offset % FREE_SLOT_WORD_BITS),
        );
    }

    /// Lists the slots `mask` names in the slab's word `word_index` as free.
    pub(super) fn insert_word(&mut self, word_index: usize, mask: u64) {
        let word = &mut self.words[word_index];
        debug_assert_eq!(*word & mask, 0, "free slot inserted twice");
        if *word == 0 {
            self.nonempty_words |= 1_u32 << word_index;
        }
        *word |= mask;
        self.free_count += mask.count_ones() as u16;
        debug_assert!(self.free_count as usize <= SLOTS_PER_SLAB);
    }

    #[cfg(test)]
    pub(super) fn pop(&mut self) -> Option<u16> {
        let nonempty_words = self.nonempty_words;
        if nonempty_words == 0 {
            debug_assert_eq!(self.free_count, 0);
            return None;
        }

        let word_index = (u32::BITS - 1 - nonempty_words.leading_zeros()) as usize;
        let word = self.words[word_index];
        debug_assert_ne!(word, 0);
        let bit_index = (u64::BITS - 1 - word.leading_zeros()) as usize;
        let mask = 1_u64 << bit_index;
        let remaining = word & !mask;
        self.words[word_index] = remaining;
        if remaining == 0 {
            self.nonempty_words &= !(1_u32 << word_index);
        }
        self.free_count -= 1;

        let offset = word_index * FREE_SLOT_WORD_BITS + bit_index;
        debug_assert!(offset < SLOTS_PER_SLAB);
        Some(offset as u16)
    }

    /// Claims every free slot of the highest word that has one: the word's index in the slab
    /// and its free bits.
    pub(super) fn pop_word(&mut self) -> Option<(usize, u64)> {
        let nonempty_words = self.nonempty_words;
        if nonempty_words == 0 {
            return None;
        }
        let word_index = (u32::BITS - 1 - nonempty_words.leading_zeros()) as usize;
        let bits = std::mem::take(&mut self.words[word_index]);
        debug_assert_ne!(bits, 0);
        self.nonempty_words &= !(1_u32 << word_index);
        self.free_count -= bits.count_ones() as u16;
        Some((word_index, bits))
    }

    pub(super) const fn len(&self) -> usize {
        self.free_count as usize
    }

    pub(super) const fn is_empty(&self) -> bool {
        self.nonempty_words == 0
    }

    pub(super) fn merge(&mut self, other: &Self) {
        for (word_index, &bits) in other
            .words
            .iter()
            .enumerate()
            .filter(|(_, bits)| **bits != 0)
        {
            self.insert_word(word_index, bits);
        }
    }
}

#[cfg(unix)]
mod reclaim;

/// The heap's cell slots. On Unix one address range reserved for every cell the heap may
/// hold keeps slots contiguous and in place, so a slot is one offset from the base; the
/// range is made accessible a slab at a time as the heap grows, and inaccessible reserved
/// pages are neither resident nor committed. Other targets keep slabs behind a table.
#[cfg(unix)]
pub(super) struct SlotArena {
    /// The reservation's first slot, dangling while there is none: the one load a slot
    /// access needs.
    base: *mut Slot,
    reservation: Lazy<Compute<reservation::Reservation>>,
    len: usize,
    decommitted_slabs: crate::bitset::BitSet,
    decommitted_count: usize,
    empty_slot: Slot,
}

#[cfg(unix)]
mod reservation;

/// A legacy arena's slot reservation, mapped by its first push.
#[cfg(unix)]
fn legacy_reservation() -> reservation::Reservation {
    reservation::Reservation::new(super::LEGACY_SLOT_CAPACITY)
}

#[cfg(unix)]
impl Default for SlotArena {
    fn default() -> Self {
        Self {
            base: std::ptr::NonNull::dangling().as_ptr(),
            reservation: Lazy::computed(legacy_reservation),
            len: 0,
            decommitted_slabs: crate::bitset::BitSet::EMPTY,
            decommitted_count: 0,
            empty_slot: Slot { cell: None },
        }
    }
}

#[cfg(unix)]
impl Drop for SlotArena {
    fn drop(&mut self) {
        self.clear();
    }
}

#[cfg(unix)]
enum SlabSlots<'a> {
    Committed(std::slice::Iter<'a, Slot>),
    Decommitted(std::iter::Take<std::iter::Repeat<&'a Slot>>),
}

#[cfg(unix)]
impl<'a> Iterator for SlabSlots<'a> {
    type Item = &'a Slot;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        match self {
            Self::Committed(iter) => iter.next(),
            Self::Decommitted(iter) => iter.next(),
        }
    }
}

#[cfg(unix)]
impl SlotArena {
    pub(super) fn with_small_capacity() -> Self {
        Self::default()
    }

    #[inline]
    pub(super) fn base(&self) -> *mut Slot {
        self.base
    }

    #[inline]
    fn slab_count(&self) -> usize {
        self.len.div_ceil(SLOTS_PER_SLAB)
    }

    #[inline]
    pub(super) fn slab_slot_len(&self, slab: usize) -> usize {
        (self.len - slab * SLOTS_PER_SLAB).min(SLOTS_PER_SLAB)
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::heap) fn is_slab_decommitted(&self, slab: usize) -> bool {
        self.decommitted_count != 0 && self.decommitted_slabs.contains(slab)
    }

    fn slab_slice(&self, slab: usize) -> &[Slot] {
        let offset = slab * SLOTS_PER_SLAB;
        let count = self.slab_slot_len(slab);
        // SAFETY: `slab` is committed and `offset + count <= self.len`.
        unsafe { std::slice::from_raw_parts(self.base().add(offset), count) }
    }

    pub(super) fn push(&mut self, slot: Slot) {
        if self.len == self.capacity() {
            let Ok(reservation) = self.reservation.demand_mut(());
            reservation.extend();
            self.base = reservation.base.as_ptr();
        }
        debug_assert!(!self.is_slab_decommitted(self.len / SLOTS_PER_SLAB));
        // SAFETY: `extend` made the slot at `len` accessible; it holds no initialized value.
        unsafe { self.base().add(self.len).write(slot) };
        self.len += 1;
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn get_mut(&mut self, index: usize) -> Option<&mut Slot> {
        if index >= self.len || self.is_slab_decommitted(index / SLOTS_PER_SLAB) {
            return None;
        }
        // SAFETY: slots below `len` in committed slabs are initialized and accessible.
        Some(unsafe { &mut *self.base().add(index) })
    }

    pub(super) fn get_two_mut(
        &mut self,
        first: usize,
        second: usize,
    ) -> Option<(&mut Slot, &mut Slot)> {
        if first == second
            || first >= self.len
            || second >= self.len
            || self.is_slab_decommitted(first / SLOTS_PER_SLAB)
            || self.is_slab_decommitted(second / SLOTS_PER_SLAB)
        {
            return None;
        }
        let base = self.base();
        // SAFETY: `first` and `second` are distinct committed indices below `len`.
        unsafe { Some((&mut *base.add(first), &mut *base.add(second))) }
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) unsafe fn get_unchecked(&self, index: usize) -> &Slot {
        debug_assert!(index < self.len);
        if self.is_slab_decommitted(index / SLOTS_PER_SLAB) {
            return &self.empty_slot;
        }
        // SAFETY: the caller proves the index is below `len` and this slab is committed.
        unsafe { &*self.base().add(index) }
    }

    pub(super) unsafe fn get_unchecked_mut(&mut self, index: usize) -> &mut Slot {
        debug_assert!(index < self.len);
        debug_assert!(!self.is_slab_decommitted(index / SLOTS_PER_SLAB));
        // SAFETY: as for `get_unchecked`, with unique access inherited from `&mut self`.
        unsafe { &mut *self.base().add(index) }
    }

    pub(super) fn iter(&self) -> impl Iterator<Item = &Slot> {
        (0..self.slab_count()).flat_map(|slab| {
            if self.is_slab_decommitted(slab) {
                SlabSlots::Decommitted(
                    std::iter::repeat(&self.empty_slot).take(self.slab_slot_len(slab)),
                )
            } else {
                SlabSlots::Committed(self.slab_slice(slab).iter())
            }
        })
    }

    pub(super) fn iter_mut(&mut self) -> impl Iterator<Item = &mut Slot> {
        self.slabs_mut().flat_map(|(_, slots)| slots.iter_mut())
    }

    /// Occupied committed slots grouped by slab, each with the flat index of its first slot,
    /// so whole-heap sweeps skip already-decommitted empty slabs.
    pub(super) fn slabs_mut(&mut self) -> impl Iterator<Item = (usize, &mut [Slot])> {
        let slab_count = self.slab_count();
        let len = self.len;
        let base = self.base();
        let decommitted = &self.decommitted_slabs;
        (0..slab_count).filter_map(move |slab| {
            (!decommitted.contains(slab)).then(|| {
                let offset = slab * SLOTS_PER_SLAB;
                let count = (len - offset).min(SLOTS_PER_SLAB);
                // SAFETY: committed slabs below `len` hold initialized `Slot`s in disjoint chunks.
                (offset, unsafe {
                    std::slice::from_raw_parts_mut(base.add(offset), count)
                })
            })
        })
    }

    pub(super) fn clear(&mut self) {
        let len = self.len;
        let base = self.base();
        self.len = 0;
        for slab in 0..len.div_ceil(SLOTS_PER_SLAB) {
            if !self.is_slab_decommitted(slab) {
                let offset = slab * SLOTS_PER_SLAB;
                let count = (len - offset).min(SLOTS_PER_SLAB);
                let slice: *mut [Slot] =
                    std::ptr::slice_from_raw_parts_mut(unsafe { base.add(offset) }, count);
                // SAFETY: the slab is committed, its slots were initialized, and `len` is now `0`.
                unsafe { std::ptr::drop_in_place(slice) };
            }
        }
        self.decommitted_slabs.clear();
        self.decommitted_count = 0;
        // Unmapping returns the slots' pages; a later push reserves afresh.
        self.reservation.release(legacy_reservation);
        self.base = std::ptr::NonNull::dangling().as_ptr();
    }

    #[inline]
    pub(super) const fn len(&self) -> usize {
        self.len
    }

    pub(super) fn capacity(&self) -> usize {
        self.reservation
            .peek()
            .map_or(0, |reservation| reservation.accessible)
    }
}

#[cfg(not(unix))]
#[derive(Default)]
pub(super) struct SlotArena {
    slabs: Vec<Box<[Slot]>>,
    len: usize,
}

#[cfg(not(unix))]
impl SlotArena {
    pub(super) fn with_small_capacity() -> Self {
        Self::default()
    }

    pub(super) fn push(&mut self, slot: Slot) {
        if self.len == self.capacity() {
            let mut slab = Vec::with_capacity(SLOTS_PER_SLAB);
            slab.resize_with(SLOTS_PER_SLAB, || Slot { cell: None });
            self.slabs.push(slab.into_boxed_slice());
        }
        let index = self.len;
        self.len += 1;
        *self.get_mut(index).unwrap() = slot;
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn get_mut(&mut self, index: usize) -> Option<&mut Slot> {
        (index < self.len).then(|| &mut self.slabs[index / SLOTS_PER_SLAB][index % SLOTS_PER_SLAB])
    }

    pub(super) fn get_two_mut(
        &mut self,
        first: usize,
        second: usize,
    ) -> Option<(&mut Slot, &mut Slot)> {
        if first == second || first >= self.len || second >= self.len {
            return None;
        }
        let first_slab = first / SLOTS_PER_SLAB;
        let second_slab = second / SLOTS_PER_SLAB;
        let first_offset = first % SLOTS_PER_SLAB;
        let second_offset = second % SLOTS_PER_SLAB;
        if first_slab == second_slab {
            let slab = &mut self.slabs[first_slab];
            if first_offset < second_offset {
                let (before_second, after_second) = slab.split_at_mut(second_offset);
                Some((&mut before_second[first_offset], &mut after_second[0]))
            } else {
                let (before_first, after_first) = slab.split_at_mut(first_offset);
                Some((&mut after_first[0], &mut before_first[second_offset]))
            }
        } else if first_slab < second_slab {
            let (before_second, after_second) = self.slabs.split_at_mut(second_slab);
            Some((
                &mut before_second[first_slab][first_offset],
                &mut after_second[0][second_offset],
            ))
        } else {
            let (before_first, after_first) = self.slabs.split_at_mut(first_slab);
            Some((
                &mut after_first[0][first_offset],
                &mut before_first[second_slab][second_offset],
            ))
        }
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) unsafe fn get_unchecked(&self, index: usize) -> &Slot {
        debug_assert!(index < self.len);
        // SAFETY: the caller proves the flat index is live; every slab has the
        // fixed size used by this decomposition.
        unsafe {
            self.slabs
                .get_unchecked(index / SLOTS_PER_SLAB)
                .get_unchecked(index % SLOTS_PER_SLAB)
        }
    }

    pub(super) unsafe fn get_unchecked_mut(&mut self, index: usize) -> &mut Slot {
        debug_assert!(index < self.len);
        // SAFETY: same flat-index invariant as `get_unchecked`, with unique
        // access inherited from `&mut self`.
        unsafe {
            self.slabs
                .get_unchecked_mut(index / SLOTS_PER_SLAB)
                .get_unchecked_mut(index % SLOTS_PER_SLAB)
        }
    }

    pub(super) fn iter(&self) -> impl Iterator<Item = &Slot> {
        self.slabs
            .iter()
            .flat_map(|slab| slab.iter())
            .take(self.len)
    }

    pub(super) fn iter_mut(&mut self) -> impl Iterator<Item = &mut Slot> {
        let len = self.len;
        self.slabs
            .iter_mut()
            .flat_map(|slab| slab.iter_mut())
            .take(len)
    }

    /// Occupied slots grouped by slab, each with the flat index of its first
    /// slot, so whole-heap passes run a plain loop per slab.
    pub(super) fn slabs_mut(&mut self) -> impl Iterator<Item = (usize, &mut [Slot])> {
        let len = self.len;
        self.slabs.iter_mut().enumerate().map(move |(slab, slots)| {
            let base = slab * SLOTS_PER_SLAB;
            let occupied = (len - base).min(SLOTS_PER_SLAB);
            (base, &mut slots[..occupied])
        })
    }
    pub(super) fn clear(&mut self) {
        self.slabs.clear();
        self.len = 0;
    }

    #[inline]
    pub(super) const fn len(&self) -> usize {
        self.len
    }

    pub(super) fn capacity(&self) -> usize {
        self.slabs.len() * SLOTS_PER_SLAB
    }

    pub(in crate::heap) fn is_slab_decommitted(&self, _slab: usize) -> bool {
        false
    }

    pub(in crate::heap) fn return_free_pages(
        &mut self,
        _free_by_slab: &[FreeSlotBitmap],
        _free_slabs: &mut Vec<u32>,
    ) {
    }

    pub(in crate::heap) fn recommit_slab(&mut self, _slab: usize) {}
}

#[cfg(test)]
mod tests;
