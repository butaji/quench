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
//! offset, zero where no live block starts), then one free bitmap per class. None of the
//! bookkeeping lives in the blocks, so a free block's pages stay untouched until a request takes
//! them. The state sits behind one lock, and no allocation happens while it is held.

use std::alloc::Layout;
use std::ffi::c_void;
use std::ptr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, Once, PoisonError};

use super::span::{self, Span};
use super::{MAX_SMALL_BYTES, PAGE_BYTES};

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
/// Bits in one word of a free bitmap.
const WORD_BITS: usize = 64;

const _: () = assert!((1 << MIN_SHIFT) == (MAX_SMALL_BYTES + 1).next_power_of_two());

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

/// Where an arena's mapping lies: `reserved` bytes of blocks, the slot table, then the bitmaps.
#[derive(Clone, Copy)]
struct Map {
    base: usize,
    reserved: usize,
}

impl Map {
    /// Slots in the request table: one per smallest-class offset.
    fn slots(self) -> usize {
        self.reserved >> MIN_SHIFT
    }

    /// Words of one class's bitmap, which has a bit for each smallest-class offset.
    fn words_per_class(self) -> usize {
        self.slots().div_ceil(WORD_BITS)
    }

    /// The request slot of the block that starts at `offset`.
    fn slot(self, offset: usize) -> *mut u32 {
        (self.base + self.reserved + (offset >> MIN_SHIFT) * SLOT_BYTES) as *mut u32
    }

    /// Word `word` of class `class`'s free bitmap.
    fn word(self, class: usize, word: usize) -> *mut u64 {
        let bitmaps = self.base + self.reserved + self.slots() * SLOT_BYTES;
        (bitmaps + (class * self.words_per_class() + word) * 8) as *mut u64
    }

    /// The word and mask of the free bit of the block that starts at `offset` in class `class`.
    fn free_bit(self, class: usize, offset: usize) -> (*mut u64, u64) {
        let index = offset >> (class as u32 + MIN_SHIFT);
        (
            self.word(class, index / WORD_BITS),
            1 << (index % WORD_BITS),
        )
    }
}

/// The arena's state, behind its lock. Every block lies below `used`, and `used` only grows
/// by whole blocks, so a block of a class starts below `used >> class bytes` in index.
struct State {
    /// Start of the used span's unused remainder, as an offset from the base.
    used: usize,
    /// Blocks handed out and not freed back.
    live: usize,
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

    /// Frees the block at `offset` of class `class`, joined with its free buddies, and returns
    /// the class and offset of the block that results.
    fn release_block(&mut self, map: Map, mut class: usize, mut offset: usize) -> (usize, usize) {
        while class + 1 < CLASSES {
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

    /// The offset of a new block of class `class`: a free block of it or of a larger class,
    /// split down to it, else the unused remainder. `None` when the span has no room left.
    fn obtain(&mut self, map: Map, class: usize) -> Option<usize> {
        let found = (class..CLASSES)
            .find_map(|larger| self.take(map, larger).map(|offset| (larger, offset)));
        if let Some((mut larger, offset)) = found {
            // The halves above the block stay free, one per class.
            while larger > class {
                larger -= 1;
                self.set_free(map, larger, offset + class_bytes(larger), true);
            }
            return Some(offset);
        }
        let bytes = class_bytes(class);
        // The block starts at a multiple of its size: the gap below becomes free blocks.
        while !self.used.is_multiple_of(bytes) {
            let gap = (self.used.trailing_zeros() - MIN_SHIFT) as usize;
            let offset = self.used;
            self.used += class_bytes(gap);
            self.release_block(map, gap, offset);
        }
        if self.used + bytes > map.reserved {
            return None;
        }
        self.used += bytes;
        Some(self.used - bytes)
    }

    /// Empties the arena, which has no block live: its used span goes in one call and reads zero
    /// after, and the used span starts over at the base.
    fn reset(&mut self, map: Map) {
        // SAFETY: no block is live, so the used span holds nothing in use.
        unsafe { libc::madvise(map.base as *mut c_void, self.used, libc::MADV_DONTNEED) };
        for class in 0..CLASSES {
            for word in 0..self.class_words(class) {
                // SAFETY: a word of a class's bitmap within the used span.
                unsafe { *map.word(class, word) = 0 };
            }
        }
        self.used = 0;
    }

    /// Returns the pages of every free block of a page or more to the kernel, one call each.
    fn release_free_pages(&self, map: Map) {
        for class in 0..CLASSES {
            if class_bytes(class) < PAGE_BYTES {
                continue;
            }
            for word in 0..self.class_words(class) {
                // SAFETY: a word of a class's bitmap within the used span.
                let mut bits = unsafe { *map.word(class, word) };
                while bits != 0 {
                    let index = word * WORD_BITS + bits.trailing_zeros() as usize;
                    bits &= bits - 1;
                    // SAFETY: a free block of whole pages holds nothing in use.
                    unsafe {
                        libc::madvise(
                            (map.base + (index << (class as u32 + MIN_SHIFT))) as *mut c_void,
                            class_bytes(class),
                            libc::MADV_DONTNEED,
                        )
                    };
                }
            }
        }
    }

    /// Returns the page-aligned tail past each live block's request: the bytes of its class
    /// beyond the request, which hold whatever an earlier, larger use of those pages left.
    fn release_live_tails(&self, map: Map) {
        for offset in (0..self.used).step_by(1 << MIN_SHIFT) {
            // SAFETY: `offset` is below the used span, so its slot is in the table.
            let requested = unsafe { *map.slot(offset) } as usize;
            if requested == 0 {
                continue;
            }
            let class = class_of(requested).expect("a live block's request has a class");
            let start = (offset + requested).next_multiple_of(PAGE_BYTES);
            let end = (offset + class_bytes(class)) & !(PAGE_BYTES - 1);
            if end > start {
                // SAFETY: the tail lies in the live block's class region, past its request.
                unsafe {
                    libc::madvise(
                        (map.base + start) as *mut c_void,
                        end - start,
                        libc::MADV_DONTNEED,
                    )
                };
            }
        }
    }
}

/// A block allocator over `reserved` bytes of address space, mapped on first use.
pub(crate) struct BuddyArena {
    /// Bytes of address space the blocks span: a power of two, at least the largest class.
    reserved: usize,
    /// Maps the arena on its first use.
    mapped: Once,
    /// The mapping's first address, or zero while unmapped or after a refused mapping.
    base: AtomicUsize,
    state: Mutex<State>,
}

impl BuddyArena {
    /// An arena over `reserved` bytes of address space, which the kernel backs as it is touched.
    pub(crate) const fn new(reserved: usize) -> Self {
        assert!(reserved.is_power_of_two() && reserved >= 1 << MAX_SHIFT);
        Self {
            reserved,
            mapped: Once::new(),
            base: AtomicUsize::new(0),
            state: Mutex::new(State { used: 0, live: 0 }),
        }
    }

    /// The mapping's length: the blocks, the slot table, and one bitmap per class.
    const fn mapping_bytes(reserved: usize) -> usize {
        let slots = reserved >> MIN_SHIFT;
        reserved + slots * SLOT_BYTES + CLASSES * slots.div_ceil(WORD_BITS) * 8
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
        let Some(class) = class_of(request_bytes(layout.size(), layout.align())) else {
            return ptr::null_mut();
        };
        let Some(map) = self.map() else {
            return ptr::null_mut();
        };
        let mut state = self.lock();
        let Some(offset) = state.obtain(map, class) else {
            return ptr::null_mut();
        };
        // SAFETY: `offset` starts a block, so its slot is in the table; the lock is held.
        unsafe { *map.slot(offset) = request_bytes(layout.size(), layout.align()) as u32 };
        state.live += 1;
        (map.base + offset) as *mut u8
    }

    /// Frees `block`, a block of this arena that `alloc` returned for `layout`. The merged block
    /// goes back to the kernel at once when it is `RETURN_ON_FREE_BYTES` or larger.
    pub(crate) fn free(&self, block: *mut u8, layout: Layout) {
        let map = self
            .map()
            .expect("a block of this arena lies in its mapping");
        let class = class_of(request_bytes(layout.size(), layout.align()))
            .expect("a block of this arena has a class");
        let offset = block as usize - map.base;
        let mut state = self.lock();
        // SAFETY: `block` is live, so its slot is in the table.
        unsafe { *map.slot(offset) = 0 };
        let (merged, merged_offset) = state.release_block(map, class, offset);
        state.live -= 1;
        if class_bytes(merged) >= RETURN_ON_FREE_BYTES {
            // SAFETY: the merged block is free, so nothing in its pages is in use.
            unsafe {
                libc::madvise(
                    (map.base + merged_offset) as *mut c_void,
                    class_bytes(merged),
                    libc::MADV_DONTNEED,
                )
            };
        }
    }

    /// Resizes the live block `block`, allocated with `layout`, to `new_size` when both sizes
    /// are in the same class: the block stays where it is and its request is updated. Returns
    /// false, and leaves the block as it is, otherwise.
    pub(crate) fn realloc_in_place(&self, block: *mut u8, layout: Layout, new_size: usize) -> bool {
        let align = layout.align();
        let new_class = class_of(request_bytes(new_size, align));
        if new_class.is_none() || new_class != class_of(request_bytes(layout.size(), align)) {
            return false;
        }
        let map = self
            .map()
            .expect("a block of this arena lies in its mapping");
        let offset = block as usize - map.base;
        let _state = self.lock();
        // SAFETY: `block` is live, so its slot is in the table; the lock is held.
        unsafe { *map.slot(offset) = request_bytes(new_size, align) as u32 };
        true
    }

    /// Returns to the kernel the pages of every free block of a page or more, and the unused tail
    /// of every live block. With no block live, the used span resets instead, in one call, so the
    /// next request starts at the arena's start.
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
            state.reset(map);
        } else {
            state.release_free_pages(map);
            state.release_live_tails(map);
        }
    }
}

#[cfg(test)]
mod tests;
