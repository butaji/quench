//! A block allocator over one reserved address range, with power-of-two classes.
//!
//! A block of class `c` is `1 << (c + MIN_SHIFT)` bytes and starts at a multiple of its size,
//! so its buddy is the block of the same size at the offset with that size's bit flipped. A
//! freed block whose buddy is free joins it into the next class, and a request with no free
//! block of its class splits a larger one, so a block freed by one request serves later
//! requests of its class and of smaller ones. A block's class follows from its request: the
//! larger of its size and its alignment.
//!
//! The mapping holds the blocks, then the request of each live block (a `u32` per smallest-class
//! offset, zero where no live block starts), then the pending list and its flags, then one free
//! bitmap per class. None of the bookkeeping lives in the blocks, so a free block's pages stay
//! untouched until a request takes them. The state sits behind one lock, and no allocation
//! happens while it is held.
//!
//! Release is incremental: every change that may leave pages to return queues its slot, so a
//! release costs what changed since the previous one, not the arena's used size.

use std::alloc::Layout;
use std::mem::size_of;
use std::ptr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, Once, PoisonError};

use super::span::{self, Span};
use super::{MAX_SMALL_BYTES, PAGE_BYTES};

mod map;
use map::Map;

/// log2 of the smallest class: the first power of two above `MAX_SMALL_BYTES`.
const MIN_SHIFT: u32 = 11;
/// log2 of the largest class, 32 MiB. A larger request is a direct mapping (`large`).
const MAX_SHIFT: u32 = 25;
/// The number of classes.
const CLASSES: usize = (MAX_SHIFT - MIN_SHIFT + 1) as usize;
/// A block whose merged class is this large or larger is returned to the kernel when freed.
const RETURN_ON_FREE_BYTES: usize = 1 << 20;
/// Bytes of one requested-size slot.
const SLOT_BYTES: usize = 4;
/// Bytes of one pending-list entry, a slot index.
const LIST_BYTES: usize = 4;
/// Bytes of one slot's pending flags.
const FLAG_BYTES: usize = 1;
/// The flag of a slot whose live block's tail may hold pages to return.
const TAIL_FLAG: u8 = 0x80;
/// The low bits of a slot's flags: the class of the free block queued at the slot, plus one, or
/// zero when no free block is queued there.
const DIRTY_MASK: u8 = !TAIL_FLAG;
/// Bits in one word of a free bitmap.
const WORD_BITS: usize = 64;

const _: () = assert!((1 << MIN_SHIFT) == (MAX_SMALL_BYTES + 1).next_power_of_two());
const _: () = assert!(CLASSES < TAIL_FLAG as usize);

/// Bytes in a block of `class`.
const fn class_bytes(class: usize) -> usize {
    1 << (class as u32 + MIN_SHIFT)
}

/// The bytes a request of `size` bytes at `align` reserves: the larger of the two, since a block
/// starts at a multiple of its class size.
fn request_bytes(size: usize, align: usize) -> usize {
    size.max(align)
}

/// The class of a request of `bytes` (see `request_bytes`): the smallest class whose blocks hold
/// it. `None` above the largest class.
fn class_of(bytes: usize) -> Option<usize> {
    (bytes <= class_bytes(CLASSES - 1))
        .then(|| (bytes.next_power_of_two().trailing_zeros().max(MIN_SHIFT) - MIN_SHIFT) as usize)
}

/// The arena's state, behind its lock. Every block lies below `used`, and `used` only grows
/// by whole blocks, so a block of a class starts below `used >> class bytes` in index.
///
/// The pending list names each slot whose pages a release may return, once: a slot is listed
/// while its flags are not zero. A free block of a page or more queues its start slot with its
/// class in the flags; a live block queues its start slot with `TAIL_FLAG`. A slot whose block has
/// changed since it was queued finds nothing to return when the list is drained.
struct State {
    /// Start of the used span's unused remainder, as an offset from the base.
    used: usize,
    /// Blocks handed out and not freed back.
    live: usize,
    /// Entries of the pending list.
    pending_len: usize,
}

impl State {
    /// Words of class `class`'s bitmap that cover the used span.
    fn class_words(&self, class: usize) -> usize {
        (self.used >> (class as u32 + MIN_SHIFT)).div_ceil(WORD_BITS)
    }

    fn is_free(&self, map: Map, class: usize, offset: usize) -> bool {
        let (word, bit) = map.free_bit(class, offset);
        // SAFETY: `map` is the arena's mapping, read under its lock.
        unsafe { *word & bit != 0 }
    }

    fn set_free(&mut self, map: Map, class: usize, offset: usize, free: bool) {
        let (word, bit) = map.free_bit(class, offset);
        // SAFETY: as in `is_free`.
        unsafe {
            if free {
                *word |= bit;
            } else {
                *word &= !bit;
            }
        }
    }

    /// Takes the lowest free block of class `class` below the used span, or `None`.
    fn take(&mut self, map: Map, class: usize) -> Option<usize> {
        for word in 0..self.class_words(class) {
            let bits_at = map.word(class, word);
            // SAFETY: as in `is_free`.
            let bits = unsafe { *bits_at };
            if bits != 0 {
                // SAFETY: as in `is_free`.
                unsafe { *bits_at = bits & (bits - 1) };
                let index = word * WORD_BITS + bits.trailing_zeros() as usize;
                return Some(index << (class as u32 + MIN_SHIFT));
            }
        }
        None
    }

    /// Lists `slot` as pending unless it is already, and returns its flags.
    fn pend(&mut self, map: Map, slot: usize) -> *mut u8 {
        let flags = map.flags(slot);
        // SAFETY: `slot` is a slot of the mapping, read under the lock.
        if unsafe { *flags } == 0 {
            // SAFETY: a slot is listed at most once, so the list has room for it.
            unsafe { *map.pending_entry(self.pending_len) = slot as u32 };
            self.pending_len += 1;
        }
        flags
    }

    /// Queues the free block at `offset` of `class` for its pages to be returned, when it is a
    /// page or more.
    fn queue_free(&mut self, map: Map, class: usize, offset: usize) {
        if class_bytes(class) < PAGE_BYTES {
            return;
        }
        let flags = self.pend(map, offset >> MIN_SHIFT);
        // SAFETY: the flags `pend` returned, under the lock.
        unsafe { *flags = (*flags & TAIL_FLAG) | (class as u8 + 1) };
    }

    /// Queues the tail of the live block at `offset`, which may hold pages past its request.
    fn queue_tail(&mut self, map: Map, offset: usize) {
        let flags = self.pend(map, offset >> MIN_SHIFT);
        // SAFETY: the flags `pend` returned, under the lock.
        unsafe { *flags |= TAIL_FLAG };
    }

    /// Marks the block at `offset` of `class` free, and queues its pages.
    fn mark_free(&mut self, map: Map, class: usize, offset: usize) {
        self.set_free(map, class, offset, true);
        self.queue_free(map, class, offset);
    }

    /// Frees the block at `offset` of class `class`, joined with its free buddies up to `max_class`,
    /// and returns the class and offset of the block that results.
    fn release_block(
        &mut self,
        map: Map,
        mut class: usize,
        mut offset: usize,
        max_class: usize,
    ) -> (usize, usize) {
        while class < max_class {
            let buddy = offset ^ class_bytes(class);
            if buddy >= self.used || !self.is_free(map, class, buddy) {
                break;
            }
            self.set_free(map, class, buddy, false);
            offset = offset.min(buddy);
            class += 1;
        }
        self.set_free(map, class, offset, true);
        (class, offset)
    }

    /// The offset of a new block of class `class`: a free block of it or of a larger class up to
    /// `max_class`, split down to it, else the unused remainder. `None` when the span has no room
    /// left. A block taken from the free blocks is queued for its tail, since its pages may be
    /// dirty; the unused remainder is untouched, so its pages need no release.
    fn obtain(&mut self, map: Map, class: usize, max_class: usize) -> Option<usize> {
        let found = (class..=max_class)
            .find_map(|larger| self.take(map, larger).map(|offset| (larger, offset)));
        if let Some((mut larger, offset)) = found {
            // The halves above the block stay free, one per class.
            while larger > class {
                larger -= 1;
                self.mark_free(map, larger, offset + class_bytes(larger));
            }
            self.queue_tail(map, offset);
            return Some(offset);
        }
        let bytes = class_bytes(class);
        // The block starts at a multiple of its size: the gap below becomes free blocks.
        while !self.used.is_multiple_of(bytes) {
            let gap = (self.used.trailing_zeros() - MIN_SHIFT) as usize;
            let offset = self.used;
            self.used += class_bytes(gap);
            let (merged, merged_offset) = self.release_block(map, gap, offset, max_class);
            self.queue_free(map, merged, merged_offset);
        }
        if self.used + bytes > map.reserved {
            return None;
        }
        self.used += bytes;
        Some(self.used - bytes)
    }

    /// Empties the arena, which has no block live: its used span goes in one call and reads zero
    /// after, and the used span starts over at the base.
    fn reset(&mut self, map: Map, max_class: usize) {
        // SAFETY: no block is live, so the used span holds nothing in use.
        unsafe { map.return_pages(0, self.used) };
        for index in 0..self.pending_len {
            // SAFETY: entries below `pending_len` are listed, under the lock.
            unsafe { map.take_pending(index) };
        }
        self.pending_len = 0;
        for class in 0..=max_class {
            for word in 0..self.class_words(class) {
                // SAFETY: a word of a class's bitmap within the used span.
                unsafe { *map.word(class, word) = 0 };
            }
        }
        self.used = 0;
    }

    /// Returns the pages the pending list names, then empties the list. A free block's pages go
    /// back only while the block is still free at the class it was queued with, and a tail only
    /// while its slot still holds a live request. Anything else has nothing to return.
    fn drain(&mut self, map: Map) {
        for index in 0..self.pending_len {
            // SAFETY: entries below `pending_len` are listed, under the lock.
            let (slot, flags) = unsafe { map.take_pending(index) };
            let offset = slot << MIN_SHIFT;
            let dirty = usize::from(flags & DIRTY_MASK);
            if dirty != 0 && self.is_free(map, dirty - 1, offset) {
                // SAFETY: a free block holds nothing in use.
                unsafe { map.return_pages(offset, class_bytes(dirty - 1)) };
            }
            if flags & TAIL_FLAG != 0 {
                release_tail(map, offset);
            }
        }
        self.pending_len = 0;
    }
}

/// Returns the page-aligned tail past the request of the live block at `offset`: the bytes of its
/// class beyond the request, which hold whatever an earlier, larger use of those pages left.
fn release_tail(map: Map, offset: usize) {
    // SAFETY: `offset` is a block start below the used span, so its slot is in the table.
    let requested = unsafe { *map.request(offset) } as usize;
    if requested == 0 {
        return;
    }
    let class = class_of(requested).expect("a live block's request has a class");
    let start = (offset + requested).next_multiple_of(PAGE_BYTES);
    let end = (offset + class_bytes(class)) & !(PAGE_BYTES - 1);
    if end > start {
        // SAFETY: the tail lies in the live block's class region, past its request.
        unsafe { map.return_pages(start, end - start) };
    }
}

/// A block allocator over `reserved` bytes of address space, mapped on first use.
pub(crate) struct BuddyArena {
    /// Bytes of address space the blocks span: a power of two, at least the largest class.
    reserved: usize,
    /// Index of the largest buddy class served by this arena.
    max_class: usize,
    /// Merged freed blocks of this size or larger return their pages immediately.
    return_on_free_bytes: usize,
    /// Maps the arena on its first use.
    mapped: Once,
    /// The mapping's first address, or zero while unmapped or after a refused mapping.
    base: AtomicUsize,
    state: Mutex<State>,
}

impl BuddyArena {
    /// An arena over `reserved` bytes using the default maximum class and return threshold.
    pub(crate) const fn new(reserved: usize) -> Self {
        Self::with_limits(reserved, MAX_SHIFT, RETURN_ON_FREE_BYTES)
    }

    /// An arena over `reserved` bytes with explicit largest buddy shift and immediate-return threshold.
    pub(crate) const fn with_limits(
        reserved: usize,
        max_shift: u32,
        return_on_free_bytes: usize,
    ) -> Self {
        assert!(max_shift >= MIN_SHIFT && max_shift <= MAX_SHIFT);
        assert!(reserved.is_power_of_two() && reserved >= 1 << max_shift);
        Self {
            reserved,
            max_class: (max_shift - MIN_SHIFT) as usize,
            return_on_free_bytes,
            mapped: Once::new(),
            base: AtomicUsize::new(0),
            state: Mutex::new(State {
                used: 0,
                live: 0,
                pending_len: 0,
            }),
        }
    }

    fn class_of(&self, bytes: usize) -> Option<usize> {
        class_of(bytes).filter(|&class| class <= self.max_class)
    }

    /// The mapping's length: the blocks, the request slots, the pending list and flags, and one
    /// bitmap per class.
    const fn mapping_bytes(reserved: usize) -> usize {
        let slots = reserved >> MIN_SHIFT;
        reserved
            + slots * (SLOT_BYTES + LIST_BYTES + FLAG_BYTES)
            + CLASSES * slots.div_ceil(WORD_BITS) * size_of::<u64>()
    }

    /// The arena's mapping, made on first call; `None` where the kernel refuses it.
    fn map(&self) -> Option<Map> {
        self.mapped.call_once(|| {
            // SAFETY: a fresh anonymous mapping, used only as this arena's blocks and state.
            let mapped = unsafe {
                span::anon(
                    Self::mapping_bytes(self.reserved),
                    libc::PROT_READ | libc::PROT_WRITE,
                    libc::MAP_NORESERVE,
                )
            };
            if mapped != libc::MAP_FAILED {
                self.base.store(mapped as usize, Ordering::Release);
            }
        });
        self.mapped_base().map(|base| Map {
            base,
            reserved: self.reserved,
        })
    }

    /// The mapping's first address, or `None` while it is unmapped.
    fn mapped_base(&self) -> Option<usize> {
        match self.base.load(Ordering::Acquire) {
            0 => None,
            base => Some(base),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether `block` is a block of this arena.
    pub(crate) fn owns(&self, block: *const u8) -> bool {
        self.mapped_base()
            .is_some_and(|base| Span::new(base, self.reserved).contains(block))
    }

    /// A block for `layout`, or null when its class is above the largest, no mapping can be had,
    /// or no room is left.
    pub(crate) fn alloc(&self, layout: Layout) -> *mut u8 {
        let request = request_bytes(layout.size(), layout.align());
        let Some(class) = self.class_of(request) else {
            return ptr::null_mut();
        };
        let Some(map) = self.map() else {
            return ptr::null_mut();
        };
        let mut state = self.lock();
        let Some(offset) = state.obtain(map, class, self.max_class) else {
            return ptr::null_mut();
        };
        // SAFETY: `offset` starts a block, so its slot is in the table; the lock is held.
        unsafe { *map.request(offset) = request as u32 };
        state.live += 1;
        (map.base + offset) as *mut u8
    }

    /// Frees `block`, a block of this arena that `alloc` returned for `layout`. The merged block
    /// goes back to the kernel at once when it is `return_on_free_bytes` or larger, and is queued
    /// for the next release otherwise.
    pub(crate) fn free(&self, block: *mut u8, layout: Layout) {
        let map = self
            .map()
            .expect("a block of this arena lies in its mapping");
        let class = self
            .class_of(request_bytes(layout.size(), layout.align()))
            .expect("a block of this arena has a class");
        let offset = block as usize - map.base;
        let mut state = self.lock();
        // SAFETY: `block` is live, so its slot is in the table.
        unsafe { *map.request(offset) = 0 };
        let (merged, merged_offset) = state.release_block(map, class, offset, self.max_class);
        state.live -= 1;
        if class_bytes(merged) >= self.return_on_free_bytes {
            // SAFETY: the merged block is free, so nothing in its pages is in use.
            unsafe { map.return_pages(merged_offset, class_bytes(merged)) };
        } else {
            state.queue_free(map, merged, merged_offset);
        }
    }

    /// Resizes the live block `block`, allocated with `layout`, to `new_size` when both sizes
    /// are in the same class: the block stays where it is and its request is updated. Returns
    /// false, and leaves the block as it is, otherwise.
    pub(crate) fn realloc_in_place(&self, block: *mut u8, layout: Layout, new_size: usize) -> bool {
        let align = layout.align();
        let new_class = self.class_of(request_bytes(new_size, align));
        if new_class.is_none() || new_class != self.class_of(request_bytes(layout.size(), align)) {
            return false;
        }
        let map = self
            .map()
            .expect("a block of this arena lies in its mapping");
        let offset = block as usize - map.base;
        let mut state = self.lock();
        // SAFETY: `block` is live, so its slot is in the table; the lock is held.
        unsafe { *map.request(offset) = request_bytes(new_size, align) as u32 };
        state.queue_tail(map, offset);
        true
    }

    /// Returns to the kernel the pages queued since the last release: each free block's pages and
    /// each live block's unused tail. With no block live, the used span resets instead, in one
    /// call, so the next request starts at the arena's start.
    pub(crate) fn release(&self) {
        let Some(base) = self.mapped_base() else {
            return;
        };
        let map = Map {
            base,
            reserved: self.reserved,
        };
        let mut state = self.lock();
        if state.used == 0 {
            return;
        }
        if state.live == 0 {
            state.reset(map, self.max_class);
        } else {
            state.drain(map);
        }
    }
}

#[cfg(test)]
mod tests;
