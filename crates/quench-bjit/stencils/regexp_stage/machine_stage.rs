//! The matcher's machine over the stencil: each row reads and writes the stage's words through this impl (`machine`).

use super::*;

impl Machine for Stencil {
    #[inline(always)]
    fn constant(&mut self, value: usize) -> usize {
        value
    }

    #[inline(always)]
    fn unset(&mut self) -> usize {
        self.program.unset
    }

    #[inline(always)]
    fn load(&mut self, register: u32) -> usize {
        // SAFETY: the frame is the run's registers.
        unsafe { *(self.s.frame as *const usize).add(register as usize) }
    }

    #[inline(always)]
    fn store(&mut self, register: u32, value: usize) {
        // SAFETY: as `load`.
        unsafe { *(self.s.frame as *mut usize).add(register as usize) = value }
    }

    #[inline(always)]
    fn taken_end(&mut self, test: UnitTest, from: usize, to: usize) -> usize {
        let mut index = from;
        while index < to {
            let unit = self.unit_at(index);
            if !self.passes(unit, test) {
                break;
            }
            index += 1;
        }
        index
    }

    #[inline(always)]
    fn ceiling(&mut self, position: usize, count: u32) -> usize {
        let length = self.s.p[LENGTH_SLOT];
        if count == UNBOUNDED {
            return length;
        }
        let reach = position + count as usize;
        if reach < length { reach } else { length }
    }

    #[inline(always)]
    fn push_restore(&mut self, register: u32, old: usize) {
        self.push_frame(RESTORE, register as usize, old);
    }

    #[inline(always)]
    fn push_capture_restore(&mut self, capture: u32, start: usize, end: usize) {
        self.push_restore(m::CAPTURE_REGISTERS * capture, start);
        self.push_restore(m::CAPTURE_REGISTERS * capture + 1, end);
    }

    #[inline(always)]
    fn push_choice(&mut self, pc: u32, position: usize) {
        let id = self.resume_id(RESUME_CHOICE, pc);
        self.push_frame(id, position, position);
    }

    #[inline(always)]
    fn push_greedy(&mut self, pc: u32, floor: usize, position: usize) {
        let id = self.resume_id(RESUME_GREEDY, pc);
        self.push_frame(id, floor, position);
    }

    #[inline(always)]
    fn push_lazy(&mut self, pc: u32, _: UnitTest, ceiling: usize, position: usize) {
        let id = self.resume_id(RESUME_LAZY, pc);
        self.push_frame(id, ceiling, position);
    }

    #[inline(always)]
    fn last_passing(&mut self, test: UnitTest, floor: usize, end: usize) -> Option<usize> {
        let mut at = end - 1;
        loop {
            let unit = self.unit_at(at);
            if self.passes(unit, test) {
                return Some(at);
            }
            if at <= floor {
                return None;
            }
            at -= 1;
        }
    }

    #[inline(always)]
    fn keep_greedy(&mut self, pc: u32, floor: usize, position: usize) {
        self.push_greedy(pc, floor, position);
    }

    #[inline(always)]
    fn keep_lazy(&mut self, pc: u32, test: UnitTest, ceiling: usize, position: usize) {
        self.push_lazy(pc, test, ceiling, position);
    }

    #[inline(always)]
    fn listed(&mut self, index: u32) -> u32 {
        // SAFETY: the instruction names one of the program's list entries.
        unsafe { *self.program.lists.add(index as usize) }
    }

    #[inline(always)]
    fn follower(&mut self, pc: u32) -> Option<UnitTest> {
        // SAFETY: the table has a word per pc, and one past the last.
        let word = unsafe { *self.program.followers.add(pc as usize) };
        (word != NO_TEST).then(|| test_of(word))
    }

    #[inline(always)]
    fn guard(&mut self, guard: u32) -> Admission<UnitTest> {
        // SAFETY: the instruction names one of the program's guards.
        let [at_start, at_end, units] = unsafe { *self.program.guards.add(guard as usize) };
        Admission {
            at_start: at_start != 0,
            at_end: at_end != 0,
            units: test_of(units),
        }
    }

    /// The lookahead's mark (the stack's top, in its slot) under a frame that a backtrack to it
    /// resumes as the body's failure; the body runs next.
    #[inline(always)]
    fn lookaround(&mut self, _: (bool, u32), at: Cursor<usize>) -> Step<usize> {
        let (slot, ..) = self.look;
        let top = self.s.p[1];
        self.set_context(CONTEXT_MARKS + slot, top);
        let id = self.resume_id(RESUME_LOOK_FAIL, at.pc);
        self.push_frame(id, at.position, 0);
        Step::Continue(at.next())
    }

    /// The body matched: a positive lookahead keeps its restores and goes on from where it
    /// began; a negative one undoes the body and fails.
    #[inline(always)]
    fn look_succeed(&mut self, _: Cursor<usize>) -> Step<usize> {
        let (slot, negative, end) = self.look;
        let mark = self.context(CONTEXT_MARKS + slot);
        let [_, position, _] = Self::frame(mark);
        if negative {
            self.undo_to(mark);
            return Step::Fail;
        }
        self.keep_restores(mark);
        Step::Continue(Cursor::at(end, position))
    }

    /// The interval of the table that holds `unit`, its ASCII part, runs its arm.
    #[inline(always)]
    fn dispatch_on(
        &mut self,
        unit: usize,
        table: u32,
        mut arm: impl FnMut(&mut Self, (u32, u32)) -> Step<usize>,
    ) -> Step<usize> {
        // SAFETY: the table's intervals lie between its start and the next table's.
        let (mut at, end) = unsafe {
            (
                *self.program.dispatch_starts.add(table as usize),
                *self.program.dispatch_starts.add(table as usize + 1),
            )
        };
        let unit = unit as u32;
        while at < end {
            // SAFETY: as above.
            let [lo, hi, first, count] = unsafe { *self.program.intervals.add(at as usize) };
            if lo <= unit && unit <= hi {
                return arm(self, (first, count));
            }
            at += 1;
        }
        Step::Fail
    }

    /// The class's matches come from `native_class_ends`, which pushes the shorter ones as
    /// choice frames itself.
    #[inline(always)]
    fn class_ends(
        &mut self,
        class: u32,
        position: usize,
        backward: bool,
        pc: u32,
    ) -> (bool, usize) {
        let choice = self.resume_id(RESUME_CHOICE, pc);
        let top = self.s.p[1];
        // SAFETY: the record's leaf is `native_class_ends`, the classes its program's.
        let ends = unsafe {
            let leaf: ClassEnds = core::mem::transmute(self.program.class_ends);
            leaf(
                self.program.classes,
                (class as usize) << 1 | backward as usize,
                self.s.p[SUBJECT_SLOT] as *const u8,
                self.s.p[LENGTH_SLOT],
                position,
                top as *mut usize,
                self.context(CONTEXT_STACK_END) as *mut usize,
                choice,
            )
        };
        if ends == CLASS_OVERFLOW {
            self.overflowed = true;
            return (false, position);
        }
        if ends == CLASS_NONE {
            return (false, position);
        }
        self.s.p[1] = top + (ends >> CLASS_COUNT_SHIFT) * FRAME_BYTES;
        (true, ends & u32::MAX as usize)
    }

    #[inline(always)]
    fn pick(&mut self, flag: bool, then: usize, otherwise: usize) -> usize {
        if flag { then } else { otherwise }
    }

    #[inline(always)]
    fn plus(&mut self, left: usize, right: usize) -> usize {
        left + right
    }

    #[inline(always)]
    fn minus(&mut self, left: usize, right: usize) -> usize {
        left - right
    }

    #[inline(always)]
    fn reach_back(&mut self, position: usize, count: u32) -> usize {
        if count == UNBOUNDED || position < count as usize {
            0
        } else {
            position - count as usize
        }
    }

    #[inline(always)]
    fn run_start(&mut self, test: UnitTest, from: usize, to: usize) -> usize {
        let mut index = from;
        while index > to {
            let unit = self.unit_at(index - 1);
            if !self.passes(unit, test) {
                break;
            }
            index -= 1;
        }
        index
    }

    #[inline(always)]
    fn same_units(
        &mut self,
        (from, to): (usize, usize),
        at: usize,
        (ignore_case, unicode): (bool, bool),
    ) -> bool {
        let (mut expected, mut actual) = (from, at);
        while expected < to {
            let (left, right) = (self.unit_at(expected), self.unit_at(actual));
            let folded = ignore_case
                && left ^ right == CASE_BIT
                && Self::mask_has(self.program.folds[usize::from(unicode)], left);
            if left != right && !folded {
                return false;
            }
            expected += 1;
            actual += 1;
        }
        true
    }

    #[inline(always)]
    fn push_greedy_back(&mut self, pc: u32, ceiling: usize, position: usize) {
        let id = self.resume_id(RESUME_GREEDY_BACK, pc);
        self.push_frame(id, ceiling, position);
    }

    #[inline(always)]
    fn push_lazy_back(&mut self, pc: u32, _: UnitTest, floor: usize, position: usize) {
        let id = self.resume_id(RESUME_LAZY_BACK, pc);
        self.push_frame(id, floor, position);
    }

    #[inline(always)]
    fn keep_greedy_back(&mut self, pc: u32, ceiling: usize, position: usize) {
        self.push_greedy_back(pc, ceiling, position);
    }

    #[inline(always)]
    fn keep_lazy_back(&mut self, pc: u32, test: UnitTest, floor: usize, position: usize) {
        self.push_lazy_back(pc, test, floor, position);
    }

    #[inline(always)]
    fn require(&mut self, flag: bool) -> bool {
        flag
    }

    #[inline(always)]
    fn when(&mut self, flag: bool, effect: impl FnOnce(&mut Self)) {
        if flag {
            effect(self);
        }
    }

    #[inline(always)]
    fn choose(
        &mut self,
        flag: bool,
        then: impl FnOnce(&mut Self) -> Step<usize>,
        otherwise: impl FnOnce(&mut Self) -> Step<usize>,
    ) -> Step<usize> {
        if flag { then(self) } else { otherwise(self) }
    }
}
