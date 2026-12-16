//! `Machine` on the interpreter's machine: every operation on its own state, inlined into
//! `Program::run`.
#[allow(clippy::wildcard_imports)]
use super::*;
use crate::backtrack::exhaustion::reserve_frames;
use crate::backtrack::matcher::{LookStage, body_matched};
use crate::canonical::canonical;

/// The interpreter's machine: the program, the subject and the run's registers and stack.
pub(in crate::backtrack) struct Concrete<'a, T: Text + ?Sized> {
    pub(in crate::backtrack) program: &'a Program,
    pub(in crate::backtrack) text: &'a T,
    pub(in crate::backtrack) registers: &'a mut [usize],
    pub(in crate::backtrack) stack: &'a mut Vec<Frame>,
}

quench_stack::projection!([T: Text + ?Sized] Concrete<'_, T> => Concrete);

impl<T: Text + ?Sized> MatchStage for Concrete<'_, T> {
    type Pos = usize;
    type Unit = u32;
    type Flag = bool;
    type Test = UnitTest;
    crate::backtrack::matcher::scalar_match_ops!();

    #[inline(always)]
    fn length(&mut self) -> usize {
        self.text.len()
    }

    #[inline(always)]
    fn unit_at(&mut self, index: usize) -> u32 {
        self.text.unit(index)
    }

    #[inline(always)]
    fn passes(&mut self, unit: u32, test: UnitTest) -> bool {
        self.program.test(test, unit)
    }

    #[inline(always)]
    fn in_ranges(&mut self, unit: u32, ranges: &[(u32, u32)]) -> bool {
        in_units(unit, ranges)
    }

    #[inline(always)]
    fn unit_equal(&mut self, left: u32, right: u32) -> bool {
        left == right
    }

    /// Under folding a unit's form is its canonical form.
    #[inline(always)]
    fn fold_unit(&mut self, unit: u32, unicode: bool) -> u32 {
        canonical(unit, unicode)
    }

    /// The interpreter's `scan_units` is `run_end` in the direction of `delta`: it tests
    /// `passes`' own table, and reads a byte subject as one slice.
    #[inline(always)]
    fn scan_units(&mut self, test: UnitTest, from: usize, delta: isize, bound: usize) -> usize {
        if delta > 0 {
            self.program.run_end::<false, _>(test, self.text, from, bound)
        } else {
            self.program.run_end::<true, _>(test, self.text, from, bound)
        }
    }
}

impl<T: Text + ?Sized> Machine for Concrete<'_, T> {
    #[inline]
    fn constant(&mut self, value: usize) -> usize {
        value
    }

    #[inline]
    fn unset(&mut self) -> usize {
        UNSET
    }

    #[inline]
    fn load(&mut self, register: u32) -> usize {
        self.registers[register as usize]
    }

    #[inline]
    fn store(&mut self, register: u32, value: usize) {
        self.registers[register as usize] = value;
    }

    #[inline(always)]
    fn ceiling(&mut self, position: usize, count: u32) -> usize {
        position.saturating_add(count as usize).min(self.text.len())
    }

    #[inline(always)]
    fn push_restore(&mut self, register: u32, value: usize) {
        self.push(Frame::Restore { register, value });
    }

    #[inline(always)]
    fn push_capture_restore(&mut self, capture: u32, start: usize, end: usize) {
        self.push(Frame::RestoreCapture {
            capture,
            start,
            end,
        });
    }

    #[inline(always)]
    fn push_choice(&mut self, pc: u32, position: usize) {
        self.push(Frame::Choice { pc, position });
    }

    #[inline(always)]
    fn push_greedy(&mut self, pc: u32, floor: usize, position: usize) {
        self.push(Frame::Greedy {
            pc,
            bound: floor,
            position,
            back: false,
        });
    }

    #[inline(always)]
    fn push_lazy(&mut self, pc: u32, test: UnitTest, ceiling: usize, position: usize) {
        self.push(Frame::Lazy {
            pc,
            test,
            bound: ceiling,
            position,
            back: false,
        });
    }

    #[inline(always)]
    fn keep_greedy(&mut self, pc: u32, floor: usize, position: usize) {
        self.keep(Frame::Greedy {
            pc,
            bound: floor,
            position,
            back: false,
        });
    }

    #[inline(always)]
    fn keep_lazy(&mut self, pc: u32, test: UnitTest, ceiling: usize, position: usize) {
        self.keep(Frame::Lazy {
            pc,
            test,
            bound: ceiling,
            position,
            back: false,
        });
    }

    #[inline]
    fn listed(&mut self, index: u32) -> u32 {
        self.program.lists[index as usize]
    }

    #[inline(always)]
    fn follower(&mut self, pc: u32) -> Option<UnitTest> {
        match self.program.instructions[pc as usize] {
            Inst::Unit(test) => Some(test),
            _ => None,
        }
    }

    #[inline]
    fn guard(&mut self, guard: u32) -> Admission<UnitTest> {
        self.program.guards[guard as usize]
    }

    /// The body runs as a nested run above a barrier (`nested_look`).
    #[inline(always)]
    fn lookaround(&mut self, (negative, end): (bool, u32), at: Cursor) -> Step {
        if self.nested_look(at.next(), negative) {
            Step::Continue(at.jump(end))
        } else {
            Step::Fail
        }
    }

    /// The nested run ends where its body matched.
    #[inline]
    fn look_succeed(&mut self, _: Cursor) -> Step {
        Step::Accept
    }

    #[inline(always)]
    fn dispatch_on(
        &mut self,
        unit: u32,
        table: u32,
        mut arm: impl FnMut(&mut Self, (u32, u32)) -> Step,
    ) -> Step {
        match self.program.dispatch_interval(table, unit) {
            Some(branches) => arm(self, branches),
            None => Step::Fail,
        }
    }

    fn class_ends(
        &mut self,
        class: u32,
        position: usize,
        backward: bool,
        pc: u32,
    ) -> (bool, usize) {
        let ends = self.program.classes[class as usize].ends(self.text, position, backward);
        let Some((&first, rest)) = ends.split_first() else {
            return (false, position);
        };
        for &end in rest.iter().rev() {
            self.push(Frame::Choice { pc, position: end });
        }
        (true, first)
    }

    #[inline(always)]
    fn pick(&mut self, flag: bool, then: usize, otherwise: usize) -> usize {
        if flag {
            then
        } else {
            otherwise
        }
    }

    #[inline]
    fn plus(&mut self, left: usize, right: usize) -> usize {
        left + right
    }

    #[inline]
    fn minus(&mut self, left: usize, right: usize) -> usize {
        left - right
    }

    #[inline(always)]
    fn reach_back(&mut self, position: usize, count: u32) -> usize {
        position.saturating_sub(count as usize)
    }

    #[inline(always)]
    fn push_greedy_back(&mut self, pc: u32, ceiling: usize, position: usize) {
        self.push(Frame::Greedy {
            pc,
            bound: ceiling,
            position,
            back: true,
        });
    }

    #[inline(always)]
    fn push_lazy_back(&mut self, pc: u32, test: UnitTest, floor: usize, position: usize) {
        self.push(Frame::Lazy {
            pc,
            test,
            bound: floor,
            position,
            back: true,
        });
    }

    #[inline(always)]
    fn keep_greedy_back(&mut self, pc: u32, ceiling: usize, position: usize) {
        self.keep(Frame::Greedy {
            pc,
            bound: ceiling,
            position,
            back: true,
        });
    }

    #[inline(always)]
    fn keep_lazy_back(&mut self, pc: u32, test: UnitTest, floor: usize, position: usize) {
        self.keep(Frame::Lazy {
            pc,
            test,
            bound: floor,
            position,
            back: true,
        });
    }

    #[inline]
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
        then: impl FnOnce(&mut Self) -> Step,
        otherwise: impl FnOnce(&mut Self) -> Step,
    ) -> Step {
        if flag {
            then(self)
        } else {
            otherwise(self)
        }
    }
}

/// The interpreter's frame stack, which `replay` runs.
impl<T: Text + ?Sized> Concrete<'_, T> {
    #[inline(always)]
    pub(in crate::backtrack) fn push(&mut self, frame: Frame) {
        let length = self.stack.len();
        if length == self.stack.capacity() && !reserve_frames(self.stack) {
            return;
        }
        // SAFETY: the check above leaves room for one more frame (`reserve_frames` cleared the
        // stack where it made none), and a `Frame` is `Copy`.
        unsafe {
            let length = self.stack.len();
            self.stack.as_mut_ptr().add(length).write(frame);
            self.stack.set_len(length + 1);
        }
    }

    #[inline(always)]
    pub(in crate::backtrack) fn keep(&mut self, frame: Frame) {
        let length = self.stack.len();
        debug_assert!(length < self.stack.capacity());
        // SAFETY: `keep` follows the `pop` that freed this slot, so it lies within the
        // capacity, and a `Frame` is `Copy`.
        unsafe {
            self.stack.as_mut_ptr().add(length).write(frame);
            self.stack.set_len(length + 1);
        }
    }

    #[inline(always)]
    pub(in crate::backtrack) fn pop(&mut self) -> Option<Frame> {
        self.stack.pop()
    }
}

impl<T: Text + ?Sized> Concrete<'_, T> {
    /// Runs the lookaround body at `body` as a nested run; whether the lookaround holds
    /// (`found != negative`), its stack effects applied. Out of line, returning a flag, so
    /// `Program::run`'s loop keeps its step in registers.
    #[inline(never)]
    fn nested_look(&mut self, body: Cursor, negative: bool) -> bool {
        let mark = self.mark();
        self.push(Frame::Barrier);
        let found = self
            .program
            .run(
                self.text,
                (body.pc, body.position, body.position),
                None,
                self.registers,
                self.stack,
            )
            .is_some();
        if !found {
            return negative;
        }
        body_matched(self, negative, mark, body.position).is_some()
    }
}

/// The interpreter's lookaround stack: a mark is the stack's length, and the body's outcome
/// keeps or undoes the frames above it (`body_matched`).
impl<T: Text + ?Sized> LookStage for Concrete<'_, T> {
    type Mark = usize;

    #[inline(always)]
    fn mark(&mut self) -> usize {
        self.stack.len()
    }

    #[inline(always)]
    fn undo_to(&mut self, mark: usize) {
        while self.stack.len() > mark {
            if let Some(frame) = self.stack.pop() {
                undo(self, frame);
            }
        }
    }

    /// A lookahead is atomic: its choices go, the restores of its captures stay for backtracking
    /// past it.
    #[inline(always)]
    fn keep_restores(&mut self, mark: usize) {
        let mut kept = mark;
        for index in mark + 1..self.stack.len() {
            if let Frame::Restore { .. } | Frame::RestoreCapture { .. } = self.stack[index] {
                self.stack[kept] = self.stack[index];
                kept += 1;
            }
        }
        self.stack.truncate(kept);
    }
}
