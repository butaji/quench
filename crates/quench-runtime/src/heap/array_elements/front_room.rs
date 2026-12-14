//! Room before a backing's values: front removals move the first value into the run's front
//! room (`RunHeader::front`, flagged `BIASED`), and front insertions take it back, so a queue or
//! deque that works at its front moves no values per operation.

use super::*;

impl UniqueElements {
    /// Drops the first value by moving the run's first value into its front room: O(1) where
    /// `remove` would move every later value, so draining an array from its front is linear.
    pub(super) fn trim_front(&mut self, arena: &mut ElementArena) {
        let header = arena.header_mut(self.0.run);
        header.front += 1;
        header.len -= 1;
        header.capacity = ((header.capacity & !BIASED) - 1) | BIASED;
    }

    /// Inserts `values` before the first value by taking back the front room front removals
    /// left, or a regrown run's (`regrow_front`): unshifting is amortized O(1).
    pub(super) fn prepend(&mut self, arena: &mut ElementArena, values: &[Value]) {
        let count = values.len();
        if self.0.front(arena) < count {
            let front = count.max(self.0.len(arena));
            self.regrow_front(arena, front);
        }
        let front = self.0.front(arena) - count;
        self.recount(arena, others(values), 0);
        let header = arena.header_mut(self.0.run);
        header.front = front as u32;
        header.len += count as u32;
        header.capacity = ((header.capacity & !BIASED) + count as u32)
            | if front == 0 { 0 } else { BIASED };
        let target = self.0.wide_ptr_mut(arena);
        // SAFETY: the front room holds `count` slots before the old first value, which the run
        // now starts at; `values` cannot alias this unique run.
        unsafe { std::ptr::copy_nonoverlapping(values.as_ptr(), target, count) };
    }

    /// Moves the values to a new run with `front` values of room before them.
    fn regrow_front(&mut self, arena: &mut ElementArena, front: usize) {
        self.0.run = arena.regrow_front(self.0.run, front as u32);
    }

    /// Moves the values back to the start of the run, clearing `BIASED`: the front room becomes
    /// capacity again.
    pub(super) fn unbias(&mut self, arena: &mut ElementArena) {
        let (front, len) = (self.0.front(arena), self.0.len(arena));
        let source = self.0.wide_ptr_mut(arena);
        let header = arena.header_mut(self.0.run);
        header.front = 0;
        header.capacity = (header.capacity & !BIASED) + front as u32;
        let target = self.0.wide_ptr_mut(arena);
        // SAFETY: the `len` values move back `front` slots within their own run; the regions may
        // overlap, which `copy` allows.
        unsafe { std::ptr::copy(source, target, len) };
    }
}
