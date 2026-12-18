//! Collection of the word heap: a non-moving mark-sweep (no word changes its value, so no
//! index is rewritten). Every table keeps a liveness and a mark bit per slot; a freed slot goes
//! to its table's free list and the next allocation there reuses it.
//!
//! Roots are the caller's (the stack and the program's constants), the boot cells
//! (`Heap::pin_boot_cells`), and the pinned symbols `true` and `false`. A reference is a word
//! that names an object (`Shape::Cell`, `Func`, `Tuple`, `Str`, `Sym`, `Big`): `alloc` and closure
//! creation return such words, so an integer is never a reference and is not scanned.

use super::arena::{Arena, CLOSURE_FIXED, Kind};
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

    /// Whether slot `i` is marked in the current collection.
    pub fn is_marked(&self, i: usize) -> bool {
        i < self.len && self.marked[bit(i).0] & bit(i).1 != 0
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
        work.push(self.input);
        if self.pinned {
            for k in 0..self.boot.len() {
                self.visit_block(self.boot[k], &mut work);
            }
        }
        for (&name, &v) in &self.globals {
            self.string_slots.mark(name as usize);
            work.push(v);
        }
        for sym in [TRUE_SYM, FALSE_SYM].into_iter().chain(self.fn_heads) {
            self.string_slots.mark(sym as usize);
        }
        self.drain(&mut work);
        self.mark_held_facts(&mut work);
        self.sweep();
    }

    fn drain(&mut self, work: &mut Vec<Boxed>) {
        while let Some(v) = work.pop() {
            self.visit(v, work);
        }
    }

    /// A fact is live while its subject is: its value is marked once the subject is, and a fact
    /// whose subject dies is dropped before the sweep frees the subject's block.
    fn mark_held_facts(&mut self, work: &mut Vec<Boxed>) {
        loop {
            let mut marked_value = false;
            for &(subject, value) in self.facts.held() {
                if marked(&self.arena, &self.string_slots, &self.big_slots, subject)
                    && !marked(&self.arena, &self.string_slots, &self.big_slots, value)
                {
                    work.push(value);
                    marked_value = true;
                }
            }
            if !marked_value {
                break;
            }
            self.drain(work);
        }
        let (arena, strings, bigs) = (&self.arena, &self.string_slots, &self.big_slots);
        self.facts.retain_held(|subject| marked(arena, strings, bigs, subject));
    }

    /// Marks what `v` names and queues what that object holds.
    fn visit(&mut self, v: Boxed, work: &mut Vec<Boxed>) {
        match v.shape() {
            Shape::Cell(off) | Shape::Tuple(off) | Shape::Func(off) => self.visit_block(off, work),
            Shape::Big(k) => {
                self.big_slots.mark(k as usize);
            }
            Shape::Str(i) | Shape::Sym(i) => {
                self.string_slots.mark(i as usize);
            }
            Shape::Int(_) | Shape::Nil | Shape::Bool(_) | Shape::Double(_) | Shape::Other => {}
        }
    }

    /// Marks the block at `off` and queues what it holds: a closure's captured values (not its
    /// function and arity), a tuple's and a cell's elements.
    fn visit_block(&mut self, off: u32, work: &mut Vec<Boxed>) {
        if !self.arena.mark(off) {
            return;
        }
        let kind = self.arena.kind(off);
        let block = self.arena.payload(off);
        if kind == Kind::Tuple {
            self.live_words += block.len();
        }
        let held = if kind == Kind::Closure { &block[CLOSURE_FIXED..] } else { block };
        work.extend_from_slice(held);
    }

    /// Frees the unmarked slots of every table and sets when the next collection is due.
    fn sweep(&mut self) {
        let [tuples, cells, closures] = self.arena.sweep();
        let live_blocks = tuples + cells + closures;
        for i in self.string_slots.sweep() {
            let text = std::mem::take(&mut self.strings[i as usize]);
            self.string_index.remove(&*text);
            self.free_strings.push(i);
        }
        for i in self.big_slots.sweep() {
            self.big_index.remove(&self.bigs[i as usize]);
            self.free_bigs.push(i);
        }
        let live = live_blocks + self.string_slots.live_count() + self.big_slots.live_count();
        self.allocs = 0;
        self.gc_due_at = GC_MIN_ALLOCS.max(live * GC_GROWTH);
        self.tuple_words = 0;
        self.tuple_words_due_at = GC_MIN_TUPLE_WORDS.max(self.live_words * GC_GROWTH);
    }
}

/// Whether `v` is live in the current collection: a block or slot its mark bit says is marked,
/// and an immediate always.
fn marked(arena: &Arena, strings: &Slots, bigs: &Slots, v: Boxed) -> bool {
    match v.shape() {
        Shape::Cell(off) | Shape::Tuple(off) | Shape::Func(off) => arena.is_marked(off),
        Shape::Str(i) | Shape::Sym(i) => strings.is_marked(i as usize),
        Shape::Big(k) => bigs.is_marked(k as usize),
        Shape::Int(_) | Shape::Nil | Shape::Bool(_) | Shape::Double(_) | Shape::Other => true,
    }
}
