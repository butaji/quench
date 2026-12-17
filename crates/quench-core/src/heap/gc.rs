//! Collection of the word heap: a non-moving mark-sweep (no word changes its value, so no
//! index is rewritten). Every table keeps a liveness and a mark bit per slot; a freed slot goes
//! to its table's free list and the next allocation there reuses it.
//!
//! Roots are the caller's (the stack and the program's constants), the boot cells
//! (`Heap::pin_boot_cells`), and the pinned symbols `true` and `false`. A reference is a word
//! that names an object (`Shape::Cell`, `Func`, `Tuple`, `Str`, `Sym`, `Big`): `alloc` and closure
//! creation return such words, so an integer is never a reference and is not scanned.

use super::{FALSE_SYM, Heap, TRUE_SYM};
use crate::repr::word::{Boxed, Shape};

/// Allocations allowed between collections, at least this many.
pub(super) const GC_MIN_ALLOCS: usize = 1 << 16;
/// The next collection is due after `GC_GROWTH` times the live objects of this one, when that
/// is more than `GC_MIN_ALLOCS`: the heap grows with the live data, not with the run.
pub(super) const GC_GROWTH: usize = 2;
/// Tuple elements allocated between collections, at least this many (see `tuple_words_due_at`).
pub(super) const GC_MIN_TUPLE_WORDS: usize = 1 << 20;

/// Liveness and mark bits of one table's slots, one bit each.
#[derive(Default)]
pub(super) struct Slots {
    len: usize,
    live: Vec<u64>,
    marked: Vec<u64>,
}

const WORD_BITS: usize = u64::BITS as usize;

fn bit(i: usize) -> (usize, u64) {
    (i / WORD_BITS, 1 << (i % WORD_BITS))
}

impl Slots {
    /// A new live slot at the end of the table.
    pub fn push(&mut self) -> usize {
        let i = self.len;
        self.len += 1;
        if self.live.len() * WORD_BITS < self.len {
            self.live.push(0);
            self.marked.push(0);
        }
        self.revive(i);
        i
    }

    /// Makes the freed slot `i` live again.
    pub fn revive(&mut self, i: usize) {
        self.live[bit(i).0] |= bit(i).1;
    }

    pub fn is_live(&self, i: usize) -> bool {
        i < self.len && self.live[bit(i).0] & bit(i).1 != 0
    }

    /// Marks live slot `i`; true when it was not marked yet (the caller then scans it).
    pub fn mark(&mut self, i: usize) -> bool {
        if !self.is_live(i) || self.marked[bit(i).0] & bit(i).1 != 0 {
            return false;
        }
        self.marked[bit(i).0] |= bit(i).1;
        true
    }

    /// Frees every live slot that is not marked, clears all marks, and returns the freed slots.
    pub fn sweep(&mut self) -> Vec<u32> {
        let mut freed = Vec::new();
        for i in 0..self.len {
            let (w, m) = bit(i);
            if self.live[w] & m != 0 && self.marked[w] & m == 0 {
                self.live[w] &= !m;
                freed.push(u32::try_from(i).expect("heap index overflow"));
            }
        }
        self.marked.iter_mut().for_each(|w| *w = 0);
        freed
    }

    pub fn live_count(&self) -> usize {
        self.live.iter().map(|w| w.count_ones() as usize).sum()
    }
}

impl Heap {
    /// Whether enough has been allocated since the last collection for another one.
    #[must_use]
    pub fn collect_due(&self) -> bool {
        self.allocs >= self.gc_due_at || self.tuple_words >= self.tuple_words_due_at
    }

    /// Frees every object not reachable from `roots`, the boot cells or the pinned symbols.
    pub fn collect<'a>(&mut self, roots: impl IntoIterator<Item = &'a [Boxed]>) {
        let mut work: Vec<Boxed> = Vec::new();
        self.live_words = 0;
        for root in roots {
            work.extend_from_slice(root);
        }
        self.facts.roots(&mut work);
        for addr in 0..self.boot_cells {
            self.visit_cell(addr, &mut work);
        }
        for (&name, &v) in &self.globals {
            self.string_slots.mark(name as usize);
            work.push(v);
        }
        for sym in [TRUE_SYM, FALSE_SYM] {
            self.string_slots.mark(sym as usize);
        }
        while let Some(v) = work.pop() {
            self.visit(v, &mut work);
        }
        self.sweep();
    }

    /// Marks what `v` names and queues what that object holds.
    fn visit(&mut self, v: Boxed, work: &mut Vec<Boxed>) {
        match v.shape() {
            Shape::Cell(a) => self.visit_cell(a as usize, work),
            Shape::Func(c) => {
                if self.closure_slots.mark(c as usize) {
                    work.extend_from_slice(&self.closures[c as usize].captured);
                }
            }
            Shape::Big(k) => {
                self.big_slots.mark(k as usize);
            }
            Shape::Str(i) | Shape::Sym(i) => {
                self.string_slots.mark(i as usize);
            }
            Shape::Tuple(i) => {
                if self.tuple_slots.mark(i as usize) {
                    self.live_words += self.span(i).len();
                    work.extend_from_slice(self.span(i));
                }
            }
            Shape::Int(_) | Shape::Nil | Shape::Bool(_) | Shape::Double(_) | Shape::Other => {}
        }
    }

    fn visit_cell(&mut self, addr: usize, work: &mut Vec<Boxed>) {
        if self.cell_slots.mark(addr) {
            work.extend_from_slice(&self.cells[addr]);
        }
    }

    /// Frees the unmarked slots of every table and sets when the next collection is due.
    fn sweep(&mut self) {
        for i in self.tuple_slots.sweep() {
            self.tuples[i as usize] = Box::default();
            self.free_tuples.push(i);
        }
        for i in self.cell_slots.sweep() {
            self.cells[i as usize] = Vec::new();
            self.free_cells.push(i);
        }
        for i in self.string_slots.sweep() {
            let text = std::mem::take(&mut self.strings[i as usize]);
            self.string_index.remove(&*text);
            self.free_strings.push(i);
        }
        for i in self.big_slots.sweep() {
            self.big_index.remove(&self.bigs[i as usize]);
            self.free_bigs.push(i);
        }
        for i in self.closure_slots.sweep() {
            self.closures[i as usize].captured = Box::default();
            self.free_closures.push(i);
        }
        let live = self.tuple_slots.live_count() + self.cell_slots.live_count() + self.string_slots.live_count() + self.big_slots.live_count() + self.closure_slots.live_count();
        self.allocs = 0;
        self.gc_due_at = GC_MIN_ALLOCS.max(live * GC_GROWTH);
        self.tuple_words = 0;
        self.tuple_words_due_at = GC_MIN_TUPLE_WORDS.max(self.live_words * GC_GROWTH);
    }
}
