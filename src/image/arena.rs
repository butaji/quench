//! The arena the image's allocations come from, at build time and at run time alike: blocks in
//! size classes, bumped from the `.qdata` range and recycled through one free list per class. Its
//! state lives in the image header, so the runtime continues the arena the build left, free lists
//! included, with no allocator to initialize.

use std::alloc::Layout;

use crate::heap::arena::SMALL_MAX;

/// The smallest block and the alignment every block has.
pub const GRANULE: usize = 16;
/// Blocks up to this size come in multiples of `GRANULE`; above it, each doubling is split into
/// `LARGE_SPLIT` classes, so a block rounds up by at most a quarter of its scale.
const SMALL_CLASSES: usize = SMALL_MAX / GRANULE;
const LARGE_SPLIT: usize = 4;
/// The power of two of the largest class (a block of the whole reservation).
const LARGE_MAX_SHIFT: u32 = usize::BITS - 1;
pub const CLASSES: usize = SMALL_CLASSES + (LARGE_MAX_SHIFT - SMALL_MAX.trailing_zeros()) as usize * LARGE_SPLIT;

/// A block's class: its size rounded up to the next class.
#[inline(always)]
fn class(size: usize) -> usize {
    if size <= SMALL_MAX {
        size.max(1).div_ceil(GRANULE) - 1
    } else {
        let exp = size.next_power_of_two().trailing_zeros();
        let octave = (exp - 1 - SMALL_MAX.trailing_zeros()) as usize;
        let base = SMALL_MAX << octave;
        let step = base / LARGE_SPLIT;
        let q = (size - base).div_ceil(step);
        SMALL_CLASSES + octave * LARGE_SPLIT + q - 1
    }
}

fn class_size(c: usize) -> usize {
    if c < SMALL_CLASSES {
        (c + 1) * GRANULE
    } else {
        let k = c - SMALL_CLASSES;
        let base = SMALL_MAX << (k / LARGE_SPLIT);
        base + base / LARGE_SPLIT * (k % LARGE_SPLIT + 1)
    }
}

#[repr(C)]
pub struct Arena {
    /// The next address never handed out, and the end of the range.
    pub top: usize,
    pub end: usize,
    /// Each class's free blocks, linked through their first word (0 ends a list).
    free: [usize; CLASSES],
}

impl Arena {
    pub const fn new(top: usize, end: usize) -> Arena {
        Arena { top, end, free: [0; CLASSES] }
    }

    /// A block for `l`, or null when the range is exhausted. A recycled block is not zeroed.
    #[inline]
    pub fn alloc(&mut self, l: Layout) -> (*mut u8, bool) {
        let c = class(l.size().max(l.align()));
        let head = self.free[c];
        if head != 0 && l.align() <= GRANULE {
            // SAFETY: a free block holds the next one's address in its first word.
            self.free[c] = unsafe { *(head as *const usize) };
            return (head as *mut u8, true);
        }
        (self.bump(class_size(c), l.align().max(GRANULE)), false)
    }

    fn bump(&mut self, size: usize, align: usize) -> *mut u8 {
        let at = self.top.next_multiple_of(align);
        if at + size > self.end {
            return std::ptr::null_mut();
        }
        self.top = at + size;
        at as *mut u8
    }

    /// Returns a block `alloc(l)` gave.
    #[inline]
    pub fn free(&mut self, p: *mut u8, l: Layout) {
        let c = class(l.size().max(l.align()));
        // SAFETY: the block is the caller's to give back and holds at least a word.
        unsafe { *(p as *mut usize) = self.free[c] };
        self.free[c] = p as usize;
    }

    /// Whether a block of `l` can grow to `size` in place (the same class).
    pub fn fits(l: Layout, size: usize) -> bool {
        class(l.size().max(l.align())) == class(size.max(l.align()))
    }

    /// Zeros every block on the free lists and clears the lists. A snapshot then leaves the dead
    /// bytes as zero pages, which the image neither stores nor faults; the runtime's arena starts
    /// with empty free lists and continues bumping at `top`.
    pub(crate) fn zero_free(&mut self) {
        for (c, head) in self.free.iter_mut().enumerate() {
            let mut p = *head;
            while p != 0 {
                // SAFETY: a free block holds the next free block's address in its first word.
                let next = unsafe { *(p as *const usize) };
                let size = class_size(c);
                // SAFETY: `p` is a free block of class `c`'s size, in the arena's range.
                unsafe { (p as *mut u8).write_bytes(0, size) };
                p = next;
            }
            *head = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classes_round_up_and_cover_every_size() {
        for size in [1, 15, 16, 17, 1000, 1024, 1025, 1280, 1281, 2048, 2049, 4096, 4097, 1 << 30] {
            let c = class(size);
            assert!(class_size(c) >= size && (c == 0 || class_size(c - 1) < size), "{size}");
        }
        assert_eq!(class(usize::MAX / 2 + 1), CLASSES - 1);
    }
}
