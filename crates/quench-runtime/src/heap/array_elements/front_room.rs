//! Room before a backing's header: front removals move the header forward over the first value's
//! slot, growing the run's front room (`RunHeader::front`, flagged `BIASED`), and front insertions
//! move it back, so a queue or deque that works at its front moves no values per operation. The
//! values stay where they are; the run's id is its header, so the owner's id follows the header.

use super::*;

impl UniqueElements {
    /// Drops the first value by moving the header one word forward over its slot: O(1) where
    /// `remove` would move every later value, so draining an array from its front is linear.
    pub(super) fn trim_front(&mut self, arena: &mut ElementArena) {
        let to = ElementRun::from_raw(self.0.run.raw() + 1);
        let run = arena.move_header(self.0.run, to);
        let header = arena.header_mut(run);
        header.front += 1;
        header.len -= 1;
        header.capacity = ((header.capacity & !BIASED) - 1) | BIASED;
        self.0.run = run;
    }

    /// Inserts `values` before the first value by moving the header back over the front room
    /// front removals left, or a regrown run's (`regrow_front`): unshifting is amortized O(1).
    pub(super) fn prepend(&mut self, arena: &mut ElementArena, values: &[Value]) {
        let count = values.len();
        if self.0.front(arena) < count {
            let front = count.max(self.0.len(arena));
            self.regrow_front(arena, front);
        }
        let front = self.0.front(arena) - count;
        self.recount(arena, others(values), 0);
        let to = ElementRun::from_raw(self.0.run.raw() - count as u32);
        let run = arena.move_header(self.0.run, to);
        let header = arena.header_mut(run);
        header.front = front as u32;
        header.len += count as u32;
        header.capacity = ((header.capacity & !BIASED) + count as u32)
            | if front == 0 { 0 } else { BIASED };
        self.0.run = run;
        let target = self.0.wide_ptr_mut(arena);
        // SAFETY: the header moved back over `count` front slots, so the new first value's
        // `count` slots are free; they hold the old header's words, already moved. `values`
        // cannot alias this unique run.
        unsafe { std::ptr::copy_nonoverlapping(values.as_ptr(), target, count) };
    }

    /// Moves the values to a new run with `front` words of room before its header.
    fn regrow_front(&mut self, arena: &mut ElementArena, front: usize) {
        self.0.run = arena.regrow_front(self.0.run, front as u32);
    }

    /// Moves the header and the values back to the start of the allocation, clearing `BIASED`:
    /// the front room becomes capacity again. The values must follow the header, so they move too.
    pub(super) fn unbias(&mut self, arena: &mut ElementArena) {
        let (front, len) = (self.0.front(arena), self.0.len(arena));
        let source = self.0.wide_ptr_mut(arena);
        let to = ElementRun::from_raw(self.0.run.raw() - front as u32);
        let run = arena.move_header(self.0.run, to);
        let header = arena.header_mut(run);
        header.front = 0;
        header.capacity = (header.capacity & !BIASED) + front as u32;
        self.0.run = run;
        let target = self.0.wide_ptr_mut(arena);
        // SAFETY: the `len` values move back `front` slots within their own allocation; the regions
        // may overlap, which `copy` allows. The header's old words were moved before this copy.
        unsafe { std::ptr::copy(source, target, len) };
    }
}
