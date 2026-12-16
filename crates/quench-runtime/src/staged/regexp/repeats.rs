//! Unit repeats, loops and the resume blocks backtracking jumps to.
use crate::staged::machine::Staged;
use super::{Emit, FIRST_OPERAND, RegexpMachine, Resume, SECOND_OPERAND};
use crate::staged::machine::Lane;
use quench_regexp::backtrack::machine::{self as m, Resumed};
use quench_regexp::backtrack::{Inst, UnitTest};

impl<M: RegexpMachine> Emit<'_, M> {
    /// The code a resume frame continues at: `sp` is the popped frame's address.
    pub(super) fn resume(&mut self, resume: Resume) {
        let frame = self.top();
        let first = self.b.raw_load(Staged::WITNESS, Lane::I64, self.flags, frame, FIRST_OPERAND);
        let second = self
            .b
            .raw_load(Staged::WITNESS, Lane::I64, self.flags, frame, SECOND_OPERAND);
        if let Resume::LookFail(pc) = resume {
            return self.look_failed(pc, first);
        }
        let entry = self.resumed(resume, first, second);
        let step = m::resume(self, entry);
        self.finish_step(step);
    }

    /// The backtrack entry of a repeat or choice frame, its operands read from the frame. A
    /// repeat's frame names the repeat; the shared row resumes after it.
    #[cfg_attr(stencil_build, inline(always))]
    fn resumed(&self, resume: Resume, first: M::Word, second: M::Word) -> Resumed<M::Word, UnitTest> {
        match resume {
            Resume::Choice(pc) => Resumed::Choice {
                pc,
                position: second,
            },
            Resume::Greedy(pc) => Resumed::Greedy {
                pc: pc + 1,
                bound: first,
                position: second,
                back: false,
            },
            Resume::Lazy(pc) => Resumed::Lazy {
                pc: pc + 1,
                test: self.repeat_test(pc),
                bound: first,
                position: second,
                back: false,
            },
            Resume::GreedyBack(pc) => Resumed::Greedy {
                pc: pc + 1,
                bound: first,
                position: second,
                back: true,
            },
            Resume::LazyBack(pc) => Resumed::Lazy {
                pc: pc + 1,
                test: self.back_repeat_test(pc),
                bound: first,
                position: second,
                back: true,
            },
            Resume::LookFail(_) => unreachable!("a lookahead failure resumes at its mark"),
        }
    }

    /// The unit test of the forward repeat at `pc`, which a lazy frame names.
    fn repeat_test(&self, pc: u32) -> UnitTest {
        let Inst::UnitRepeat { test, .. } = self.plan.insts[pc as usize] else {
            unreachable!("a lazy frame names a repeat")
        };
        test
    }

    /// The unit test of the backward repeat at `pc`, which a backward lazy frame names.
    fn back_repeat_test(&self, pc: u32) -> UnitTest {
        let Inst::UnitRepeatBack { test, .. } = self.plan.insts[pc as usize] else {
            unreachable!("a backward lazy frame names a backward repeat")
        };
        test
    }
}
