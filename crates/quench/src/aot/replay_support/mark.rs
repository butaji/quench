//! The marking of a collection (`Heap::collect`): the words of the roots and of each marked object, followed through
//! the heap's pages to every object they reach. A word marks the object it points at or into, once, and pushes an
//! object that may hold pointers onto the mark stack, so each object is read once.

use super::cells::{RECIPROCAL_SHIFT, cut};
use super::{
    BITMAP_WORD_BITS, CLASSES, ENTRY_WORDS, Heap, PAGE_LARGE, PAGE_LARGE_BYTES, PAGE_SHIFT,
    PAGE_SPANNED, WORD_BYTES, WORD_SHIFT,
};

impl Heap {
    /// Marks the objects the words in `start..end` name, and every object they reach.
    ///
    /// # Safety
    /// `start..end` is readable memory; the run's one thread owns the heap.
    pub(super) unsafe fn mark_range(&mut self, start: usize, end: usize) {
        unsafe {
            let mut trace = Trace {
                depth: 0,
                live: self.live,
            };
            let mut at = (start + WORD_BYTES - 1) & !(WORD_BYTES - 1);
            while at + WORD_BYTES <= end {
                trace = self.mark_word(*(at as *const usize), trace);
                at += WORD_BYTES;
            }
            while trace.depth > 0 {
                trace.depth -= 1;
                let entry = self.stack.add(trace.depth * ENTRY_WORDS);
                let (object, bytes) = (*entry, *entry.add(1));
                let mut word = object;
                while word < object + bytes {
                    trace = self.mark_word(*(word as *const usize), trace);
                    word += WORD_BYTES;
                }
            }
            self.live = trace.live;
        }
    }

    /// Marks the object `word` points at or into, if it is a heap object not yet marked: a cell of the class its page
    /// holds, here; a large object's on its cold way (`mark_spanned`).
    ///
    /// # Safety
    /// The run's one thread owns the heap.
    #[inline(always)]
    unsafe fn mark_word(&self, word: usize, trace: Trace) -> Trace {
        if word.wrapping_sub(self.base) >= self.top - self.base {
            return trace;
        }
        let page = self.page_index(word);
        // SAFETY: the kind table covers the heap.
        let kind = usize::from(unsafe { *self.kinds.add(page) });
        let Some(cut) = cut(kind) else {
            // SAFETY: the caller's contract.
            return unsafe { self.mark_spanned(page, trace) };
        };
        // SAFETY: the span table covers the heap.
        let start = self.base + ((unsafe { *self.spans.add(page) } as usize) << PAGE_SHIFT);
        let cell =
            (((word - start) as u64 * u64::from(cut.reciprocal)) >> RECIPROCAL_SHIFT) as usize;
        let size = usize::from(cut.bytes);
        // SAFETY: the cell starts in the run; one in the tail past its last cell (a word no object holds, as a number
        // may look like) reaches at most a cell into the next page or the reservation's slack (`HEAP_SLACK_PAGES`),
        // and its mark is cleared with the run's (`sweep`): it keeps what it names, which is only memory.
        unsafe { self.mark_object((start + cell * size, size), kind < CLASSES, trace) }
    }

    /// `mark_word` on a page no class holds: the large object it starts or continues, or nothing in the pool's.
    ///
    /// # Safety
    /// `page` is a page of the heap; the run's one thread owns the heap.
    #[cold]
    #[inline(never)]
    unsafe fn mark_spanned(&self, mut page: usize, trace: Trace) -> Trace {
        unsafe {
            let mut kind = *self.kinds.add(page);
            if kind == PAGE_SPANNED {
                page = *self.spans.add(page) as usize;
                kind = *self.kinds.add(page);
            }
            if !matches!(kind, PAGE_LARGE | PAGE_LARGE_BYTES) {
                return trace;
            }
            let start = self.base + (page << PAGE_SHIFT);
            self.mark_object(
                (start, (*self.spans.add(page) as usize) << PAGE_SHIFT),
                kind == PAGE_LARGE,
                trace,
            )
        }
    }

    /// Marks the object of `bytes` at `object`, if not yet marked, and pushes it to be read where it may hold pointers.
    ///
    /// # Safety
    /// `object` is the start of a heap object; the run's one thread owns the heap.
    #[inline(always)]
    unsafe fn mark_object(
        &self,
        (object, bytes): (usize, usize),
        scanned: bool,
        trace: Trace,
    ) -> Trace {
        unsafe {
            let bit = (object - self.base) >> WORD_SHIFT;
            let slot = self.marks.add(bit / BITMAP_WORD_BITS);
            let mask = 1u64 << (bit % BITMAP_WORD_BITS);
            if *slot & mask != 0 {
                return trace;
            }
            *slot |= mask;
            let live = trace.live + bytes;
            if !scanned {
                return Trace { live, ..trace };
            }
            let entry = self.stack.add(trace.depth * ENTRY_WORDS);
            *entry = object;
            *entry.add(1) = bytes;
            Trace {
                depth: trace.depth + 1,
                live,
            }
        }
    }
}

/// A marking's running state, which stays in registers across the words it reads: the mark stack's depth and the
/// bytes found live.
#[derive(Clone, Copy)]
struct Trace {
    depth: usize,
    live: usize,
}
