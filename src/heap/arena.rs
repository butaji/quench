//! The arena every collected object and buffer is carved from. A small block (up to `SMALL_MAX`
//! bytes) has a size class of `GRAIN` bytes: it is bumped from a chunk, and freed onto its class's
//! free list for the next block of that class, with no header (the owner knows each block's size).
//! A larger block comes from the system allocator. `bytes` counts what is allocated, so after a
//! sweep it is exactly the live heap: the collector's trigger reads it.

use std::alloc::{Layout, alloc, dealloc};
use std::ptr::null_mut;

/// The size-class granularity, and every block's alignment.
pub const GRAIN: usize = 8;
/// The largest small block.
pub const SMALL_MAX: usize = 1 << 10;
const CLASSES: usize = SMALL_MAX / GRAIN;
/// Bytes the arena takes from the system at a time for small blocks: pages count toward the
/// resident set only once a block in them is used.
const CHUNK: usize = 1 << 18;

/// A free block: the link to the next free block of its class.
struct Free {
    next: *mut Free,
}

pub struct Arena {
    /// The free list of each class (index: size in grains).
    free: [*mut Free; CLASSES + 1],
    bump: *mut u8,
    end: *mut u8,
    chunks: Vec<*mut u8>,
    /// Bytes allocated: small blocks at their class size, large ones at their own.
    pub bytes: usize,
}

/// The class of a block of `size` bytes: its size in grains.
#[inline(always)]
const fn class(size: usize) -> usize {
    size.div_ceil(GRAIN)
}

fn large(size: usize) -> Layout {
    Layout::from_size_align(size, GRAIN).expect("block size")
}

impl Default for Arena {
    fn default() -> Arena {
        Arena::new()
    }
}

impl Arena {
    pub fn new() -> Arena {
        Arena { free: [null_mut(); CLASSES + 1], bump: null_mut(), end: null_mut(), chunks: Vec::new(), bytes: 0 }
    }
    /// A block of `size` (nonzero) bytes, aligned to `GRAIN`, uninitialized.
    #[inline]
    pub fn alloc(&mut self, size: usize) -> *mut u8 {
        let c = class(size);
        if c > CLASSES {
            return self.alloc_large(size);
        }
        self.bytes += c * GRAIN;
        let f = self.free[c];
        if f.is_null() {
            return self.carve(c * GRAIN);
        }
        // SAFETY: a free-list entry is a free block of this class holding its link.
        self.free[c] = unsafe { (*f).next };
        f.cast()
    }
    /// Frees a block `alloc(size)` returned.
    ///
    /// # Safety
    /// `p` is a live block of this arena allocated with `size`; it is not used again.
    #[inline]
    pub unsafe fn free(&mut self, p: *mut u8, size: usize) {
        let c = class(size);
        if c > CLASSES {
            self.bytes -= size;
            // SAFETY: as the contract: a large block from the system allocator.
            return unsafe { dealloc(p, large(size)) };
        }
        self.bytes -= c * GRAIN;
        let f = p.cast::<Free>();
        // SAFETY: the block is at least one grain, aligned, and now free.
        unsafe { f.write(Free { next: self.free[c] }) };
        self.free[c] = f;
    }
    #[inline]
    fn carve(&mut self, size: usize) -> *mut u8 {
        if (self.end as usize) - (self.bump as usize) < size {
            self.refill();
        }
        let p = self.bump;
        // SAFETY: within the chunk (checked above).
        self.bump = unsafe { p.add(size) };
        p
    }
    /// Starts a new chunk; the old one's tail becomes a free block of its class.
    #[cold]
    fn refill(&mut self) {
        let tail = (self.end as usize) - (self.bump as usize);
        if tail >= GRAIN {
            let c = tail / GRAIN;
            self.bytes += c * GRAIN;
            // SAFETY: the tail is unused space of the chunk, a whole number of grains.
            unsafe { self.free(self.bump, c * GRAIN) };
        }
        // SAFETY: a nonzero size.
        let p = unsafe { alloc(large(CHUNK)) };
        assert!(!p.is_null(), "out of memory");
        self.chunks.push(p);
        self.bump = p;
        // SAFETY: the chunk's end.
        self.end = unsafe { p.add(CHUNK) };
    }
    #[cold]
    fn alloc_large(&mut self, size: usize) -> *mut u8 {
        self.bytes += size;
        // SAFETY: a nonzero size.
        let p = unsafe { alloc(large(size)) };
        assert!(!p.is_null(), "out of memory");
        p
    }
    /// A block holding `v`.
    pub fn boxed<T>(&mut self, v: T) -> *mut T {
        const { assert!(align_of::<T>() <= GRAIN) };
        let p = self.alloc(size_of::<T>()).cast::<T>();
        // SAFETY: a fresh block of `T`'s size and alignment.
        unsafe { p.write(v) };
        p
    }
    /// Frees a block `boxed` returned (dropping nothing: arena objects own no Rust resources).
    ///
    /// # Safety
    /// As `free`.
    pub unsafe fn unbox<T>(&mut self, p: *mut T) {
        // SAFETY: as the contract.
        unsafe { self.free(p.cast(), size_of::<T>()) }
    }

    /// Frees the chunks with no live block and zeros every free block of the rest, clearing the
    /// free lists. A startup heap then stores only live object bytes in its image; the runtime
    /// arena starts with empty free lists and allocates new chunks as needed.
    pub(crate) fn zero_free_for_image(&mut self) {
        let n = self.chunks.len();
        if n == 0 {
            return;
        }
        // Locate each free block's chunk by its range, without assuming allocation order.
        let mut bases: Vec<(usize, usize)> = self.chunks.iter().enumerate().map(|(i, &p)| (p as usize, i)).collect();
        bases.sort_unstable();
        let chunk_of = |p: *mut u8| {
            let at = p as usize;
            let i = bases.partition_point(|&(b, _)| b <= at);
            (i > 0).then(|| bases[i - 1]).filter(|&(b, _ci)| at < b + CHUNK).map(|(b, ci)| (ci, b))
        };
        let mut free_bytes = vec![0usize; n];
        for (c, &head) in self.free.iter().enumerate().skip(1) {
            let mut p = head;
            while !p.is_null() {
                // SAFETY: a free block holds the link to the next block of its class.
                let next = unsafe { (*p).next };
                if let Some((ci, _)) = chunk_of(p.cast()) {
                    free_bytes[ci] += c * GRAIN;
                }
                p = next;
            }
        }
        let cur = self.chunks.iter().position(|&p| self.bump >= p && self.bump <= p.wrapping_add(CHUNK));
        let mut drop = vec![false; n];
        for i in 0..n {
            let tail = if Some(i) == cur { self.end as usize - self.bump as usize } else { 0 };
            drop[i] = free_bytes[i] + tail == CHUNK;
        }
        for (c, &head) in self.free.iter().enumerate().skip(1) {
            let mut p = head;
            while !p.is_null() {
                // SAFETY: a free block holds the link to the next block of its class.
                let next = unsafe { (*p).next };
                if let Some((ci, _)) = chunk_of(p.cast()) {
                    if !drop[ci] {
                        // SAFETY: a free block of class `c` holds `c` grains of bytes.
                        unsafe { (p as *mut u8).write_bytes(0, c * GRAIN) };
                    }
                }
                p = next;
            }
        }
        self.free = [null_mut(); CLASSES + 1];
        let old = std::mem::take(&mut self.chunks);
        for (i, p) in old.into_iter().enumerate() {
            if drop[i] {
                if Some(i) == cur {
                    self.bump = null_mut();
                    self.end = null_mut();
                }
                // SAFETY: a chunk was allocated with `large(CHUNK)` by `refill`.
                unsafe { std::alloc::dealloc(p, large(CHUNK)) };
            } else {
                self.chunks.push(p);
            }
        }
    }
}

impl Drop for Arena {
    fn drop(&mut self) {
        // SAFETY: each chunk was allocated with this layout and is freed once, here.
        self.chunks.iter().for_each(|&p| unsafe { dealloc(p, large(CHUNK)) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_are_recycled_by_class_and_counted() {
        let mut a = Arena::new();
        let p = a.alloc(20);
        assert_eq!(a.bytes, 24);
        // SAFETY: allocated just above with this size.
        unsafe { a.free(p, 20) };
        assert_eq!(a.bytes, 0);
        assert_eq!(a.alloc(24), p);
        let big = a.alloc(SMALL_MAX + 1);
        assert_eq!(a.bytes, 24 + SMALL_MAX + 1);
        // SAFETY: as above.
        unsafe { a.free(big, SMALL_MAX + 1) };
    }
}
