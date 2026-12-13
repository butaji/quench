//! Unit repeats, loops and the resume blocks backtracking jumps to.
use crate::staged::machine::Staged;
use super::{Emit, FIRST_OPERAND, RegexpMachine, Resume, SECOND_OPERAND};
use crate::staged::machine::{Binary, Lane, Relation};
use quench_regexp::backtrack::machine::{self as m, Resumed};
use quench_regexp::backtrack::matcher::MatchStage;
use quench_regexp::backtrack::{Inst, UnitTest};

impl<M: RegexpMachine> Emit<'_, M> {
    /// The first position in `from..to` whose unit fails `test`, or `to`.
    pub(super) fn scan(&mut self, test: UnitTest, from: M::Word, to: M::Word) -> M::Word {
        let (head, body, exit) = (self.b.new_block(Staged::WITNESS), self.b.new_block(Staged::WITNESS), self.b.new_block(Staged::WITNESS));
        let index = self.b.block_parameter(Staged::WITNESS, head, Lane::I64);
        let end = self.b.block_parameter(Staged::WITNESS, exit, Lane::I64);
        self.b.goto(Staged::WITNESS, head, &[from]);
        self.b.enter_open(Staged::WITNESS, head);
        let inside = self.compare(Relation::UnsignedLess, index, to);
        self.b.branch_if(Staged::WITNESS, inside, (body, &[]), (exit, &[index]));
        self.b.enter_open(Staged::WITNESS, body);
        let unit = self.unit_at(index);
        let passes = self.passes(unit, test);
        let next = self.b.raw_binary_imm(Staged::WITNESS, Binary::Add, index, 1);
        self.b.branch_if(Staged::WITNESS, passes, (head, &[next]), (exit, &[index]));
        self.b.enter_open(Staged::WITNESS, exit);
        end
    }

    /// The start of the run of units from `from` back to at least `to` that pass `test`.
    pub(super) fn scan_down(&mut self, test: UnitTest, from: M::Word, to: M::Word) -> M::Word {
        let (head, body, exit) = (self.b.new_block(Staged::WITNESS), self.b.new_block(Staged::WITNESS), self.b.new_block(Staged::WITNESS));
        let index = self.b.block_parameter(Staged::WITNESS, head, Lane::I64);
        let start = self.b.block_parameter(Staged::WITNESS, exit, Lane::I64);
        self.b.goto(Staged::WITNESS, head, &[from]);
        self.b.enter_open(Staged::WITNESS, head);
        let above = self.compare(Relation::UnsignedGreater, index, to);
        self.b.branch_if(Staged::WITNESS, above, (body, &[]), (exit, &[index]));
        self.b.enter_open(Staged::WITNESS, body);
        let before = self.b.raw_binary_imm(Staged::WITNESS, Binary::Add, index, -1);
        let unit = self.unit_at(before);
        let passes = self.passes(unit, test);
        self.b
            .branch_if(Staged::WITNESS, passes, (head, &[before]), (exit, &[index]));
        self.b.enter_open(Staged::WITNESS, exit);
        start
    }

    /// The last unit in `floor..end` that passes `test`, branching to the backtrack block
    /// where none does.
    pub(super) fn scan_back(&mut self, test: UnitTest, floor: M::Word, end: M::Word) -> M::Word {
        let (look, lower, found) = (self.b.new_block(Staged::WITNESS), self.b.new_block(Staged::WITNESS), self.b.new_block(Staged::WITNESS));
        let at = self.b.block_parameter(Staged::WITNESS, look, Lane::I64);
        let last = self.b.raw_binary_imm(Staged::WITNESS, Binary::Add, end, -1);
        self.b.goto(Staged::WITNESS, look, &[last]);
        self.b.enter_open(Staged::WITNESS, look);
        let unit = self.unit_at(at);
        let passes = self.passes(unit, test);
        let more = self.b.new_block(Staged::WITNESS);
        self.branch(passes, found, more);
        self.b.enter_open(Staged::WITNESS, more);
        let above = self.compare(Relation::UnsignedGreater, at, floor);
        self.branch(above, lower, self.backtrack);
        self.b.enter_open(Staged::WITNESS, lower);
        let below = self.b.raw_binary_imm(Staged::WITNESS, Binary::Add, at, -1);
        self.b.goto(Staged::WITNESS, look, &[below]);
        self.b.enter_open(Staged::WITNESS, found);
        at
    }

    /// The code a resume frame continues at: `sp` is the popped frame's address.
    pub(super) fn resume(&mut self, resume: Resume) {
        let frame = self.top();
        let first = self.b.raw_load(Staged::WITNESS, Lane::I64, self.flags, frame, FIRST_OPERAND);
        let second = self
            .b
            .raw_load(Staged::WITNESS, Lane::I64, self.flags, frame, SECOND_OPERAND);
        // A repeat's frame names the repeat; the shared row resumes after it.
        let entry = match resume {
            Resume::Choice(pc) => Resumed::Choice {
                pc,
                position: second,
            },
            Resume::Greedy(pc) => Resumed::Greedy {
                pc: pc + 1,
                floor: first,
                position: second,
            },
            Resume::Lazy(pc) => Resumed::Lazy {
                pc: pc + 1,
                test: self.repeat_test(pc),
                ceiling: first,
                position: second,
            },
            Resume::GreedyBack(pc) => Resumed::GreedyBack {
                pc: pc + 1,
                ceiling: first,
                position: second,
            },
            Resume::LazyBack(pc) => Resumed::LazyBack {
                pc: pc + 1,
                test: self.back_repeat_test(pc),
                floor: first,
                position: second,
            },
            Resume::LookFail(pc) => return self.look_failed(pc, first),
        };
        let step = m::resume(self, entry);
        self.finish_step(step);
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
