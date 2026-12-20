//! The allocator of the multi-threaded executables (`qx`, the test harness): the system allocator
//! (musl's, one lock for every thread) behind a free list per thread and size class, so VMs on
//! worker threads (par-map, tests) allocate without meeting. Small blocks a thread frees go to its
//! own lists and serve its next allocations of the class; the lists go back to the system when the
//! thread ends. `quench-exp` runs one thread and keeps its own allocator (`image::alloc`).

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::ptr::null_mut;

/// The granule of a size class (the image arena's): also the alignment every pooled block has.
use crate::image::arena::GRANULE;
/// Size classes: blocks up to `CLASSES * GRANULE` bytes are pooled, larger ones go to the system.
const CLASSES: usize = 32;
/// Blocks a list keeps; a free beyond it goes to the system, bounding what a thread holds.
const KEEP: u32 = 256;

/// The calling thread's lists: each class's first free block (a block's first word links the
/// next), and how many each holds.
#[thread_local]
static HEADS: [Cell<*mut u8>; CLASSES] = [const { Cell::new(null_mut()) }; CLASSES];
#[thread_local]
static COUNTS: [Cell<u32>; CLASSES] = [const { Cell::new(0) }; CLASSES];

thread_local! {
    /// Returns the thread's lists to the system when the thread ends; set at its first pooled free.
    static RELEASE: Release = const { Release };
}

struct Release;

impl Drop for Release {
    fn drop(&mut self) {
        for (c, count) in COUNTS.iter().enumerate() {
            // SAFETY: the list holds blocks of class `c` from `System`, linked through their first word.
            unsafe { drain(c) };
            count.set(KEEP);
        }
    }
}

/// Frees every block of class `c`'s list to the system.
unsafe fn drain(c: usize) {
    let mut p = HEADS[c].replace(null_mut());
    while !p.is_null() {
        // SAFETY: a pooled block's first word links the next.
        let next = unsafe { *p.cast::<*mut u8>() };
        // SAFETY: allocated by `System` with the class's layout.
        unsafe { System.dealloc(p, class_layout(c)) };
        p = next;
    }
}

/// The class of `l`, when it is pooled.
#[inline(always)]
fn class(l: Layout) -> Option<usize> {
    (l.align() <= GRANULE && l.size() <= CLASSES * GRANULE).then(|| l.size().max(1).div_ceil(GRANULE) - 1)
}

#[inline(always)]
fn class_layout(c: usize) -> Layout {
    // SAFETY: a nonzero multiple of a power-of-two alignment.
    unsafe { Layout::from_size_align_unchecked((c + 1) * GRANULE, GRANULE) }
}

pub struct PoolAlloc;

// SAFETY: a pooled block is a `System` block of its class's layout, handed out once: a list holds
// only freed blocks, and every block of a class has room and alignment for any layout of it.
unsafe impl GlobalAlloc for PoolAlloc {
    #[inline]
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let Some(c) = class(l) else { return unsafe { System.alloc(l) } };
        let p = HEADS[c].get();
        if p.is_null() {
            return unsafe { System.alloc(class_layout(c)) };
        }
        // SAFETY: a pooled block's first word links the next.
        HEADS[c].set(unsafe { *p.cast::<*mut u8>() });
        COUNTS[c].set(COUNTS[c].get() - 1);
        p
    }

    #[inline]
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        // A large block comes zeroed from the system (fresh pages cost no write); a pooled one is
        // written here.
        if class(l).is_none() {
            return unsafe { System.alloc_zeroed(l) };
        }
        let p = unsafe { self.alloc(l) };
        if !p.is_null() {
            // SAFETY: the block holds `l.size()` bytes, all of them the caller's.
            unsafe { p.write_bytes(0, l.size()) };
        }
        p
    }

    #[inline]
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        let Some(c) = class(l) else { return unsafe { System.dealloc(p, l) } };
        if COUNTS[c].get() >= KEEP || RELEASE.try_with(|_| ()).is_err() {
            return unsafe { System.dealloc(p, class_layout(c)) };
        }
        // SAFETY: the block is the caller's to free and has room for a link.
        unsafe { *p.cast::<*mut u8>() = HEADS[c].get() };
        HEADS[c].set(p);
        COUNTS[c].set(COUNTS[c].get() + 1);
    }

    #[inline]
    unsafe fn realloc(&self, p: *mut u8, l: Layout, size: usize) -> *mut u8 {
        // SAFETY: `l`'s alignment with a size the caller guarantees is valid.
        let new = unsafe { Layout::from_size_align_unchecked(size, l.align()) };
        match (class(l), class(new)) {
            (Some(a), Some(b)) if a == b => p,
            (None, None) => unsafe { System.realloc(p, l, size) },
            _ => {
                let q = unsafe { self.alloc(new) };
                if !q.is_null() {
                    // SAFETY: both blocks hold the smaller size; they are distinct.
                    unsafe { std::ptr::copy_nonoverlapping(p, q, l.size().min(size)) };
                    unsafe { self.dealloc(p, l) };
                }
                q
            }
        }
    }
}
