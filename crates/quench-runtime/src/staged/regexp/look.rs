//! Lookaheads in native code: the body runs above a mark on the stack (`begin_look`); reaching
//! `LookSucceed` decides it (`end_look`), and a backtrack down to the mark fails it (`missed_look`).
//! The decisions are the matcher's, shared with the stencil; this file is the stack's moves.
//! The interpreter runs a lookahead as a nested run instead (`Concrete::nested_look`).
use super::{Emit, FIRST_OPERAND, FRAME_BYTES, RESTORE, RegexpMachine, Resume, SECOND_OPERAND};
use crate::staged::machine::Staged;
use crate::staged::machine::{Binary, Lane, Relation};
use quench_regexp::backtrack::Inst;
use quench_regexp::backtrack::matcher::{LookStage, NativeLook, end_look, missed_look};

impl<M: RegexpMachine> Emit<'_, M> {
    /// The variable holding the mark of the lookahead keyed `look` (its pc).
    fn mark_variable(&mut self, look: u32) -> M::Variable {
        if let Some(mark) = self.tables.marks[look as usize] {
            return mark;
        }
        let mark = self.b.declare_variable(Staged::WITNESS, Lane::I64);
        self.tables.marks[look as usize] = Some(mark);
        mark
    }

    /// The lookahead whose body ends at the `LookSucceed` at `pc`, and whether it is negative.
    pub(super) fn look_of(&self, pc: u32) -> (u32, bool) {
        let look = self.tables.looks_ending[pc as usize + 1]
            .expect("a LookSucceed ends a lookahead's body");
        let Inst::Look { negative, .. } = self.plan.insts[look as usize] else {
            unreachable!("a lookahead")
        };
        (look, negative)
    }

    /// The body of the lookahead ending at the `LookSucceed` at `pc` matched.
    pub(super) fn look_succeed(&mut self, pc: u32) {
        let (look, negative) = self.look_of(pc);
        let Inst::Look { end, .. } = self.plan.insts[look as usize] else {
            unreachable!("a lookahead")
        };
        let step = end_look(self, look, (negative, end));
        self.finish_step(step);
    }

    /// The backtrack popped the mark: the body found no match.
    pub(super) fn look_failed(&mut self, pc: u32, position: M::Word) {
        let Inst::Look { negative, end } = self.plan.insts[pc as usize] else {
            unreachable!("a lookahead's mark")
        };
        let step = missed_look((negative, end), position);
        self.finish_step(step);
    }

    /// Copies the frame at `from` onto the frame at `to`, and advances `to` past it.
    fn copy_restore(&mut self, from: M::Variable, to: M::Variable) {
        let flags = self.flags;
        let (source, target) = (
            self.b.read_variable(Staged::WITNESS, from),
            self.b.read_variable(Staged::WITNESS, to),
        );
        for offset in [0, FIRST_OPERAND, SECOND_OPERAND] {
            let word = self
                .b
                .raw_load(Staged::WITNESS, Lane::I64, flags, source, offset);
            self.b.raw_store(
                Staged::WITNESS,
                Lane::I64,
                flags,
                (word, false),
                target,
                offset,
            );
        }
        let target = self
            .b
            .raw_binary_imm(Staged::WITNESS, Binary::Add, target, FRAME_BYTES);
        self.b.define_variable(Staged::WITNESS, to, target);
    }

    /// Moves the scan cursor `from` past the entry it reads.
    fn advance_past_entry(&mut self, from: M::Variable) {
        let source = self.b.read_variable(Staged::WITNESS, from);
        let source = self
            .b
            .raw_binary_imm(Staged::WITNESS, Binary::Add, source, FRAME_BYTES);
        self.b.define_variable(Staged::WITNESS, from, source);
    }
}

impl<M: RegexpMachine> LookStage for Emit<'_, M> {
    type Mark = M::Word;

    fn mark(&mut self) -> M::Word {
        self.top()
    }

    /// Pops and undoes every entry above `mark`, down to the mark, which leaves the top there.
    fn undo_to(&mut self, mark: M::Word) {
        let (pop, restore, done) = (
            self.b.new_block(Staged::WITNESS),
            self.b.new_block(Staged::WITNESS),
            self.b.new_block(Staged::WITNESS),
        );
        let above = self
            .b
            .raw_binary_imm(Staged::WITNESS, Binary::Add, mark, FRAME_BYTES);
        self.b.goto(Staged::WITNESS, pop, &[]);
        self.b.enter_open(Staged::WITNESS, pop);
        let top = self.top();
        let empty = self.compare(Relation::Equal, top, above);
        let next = self.b.new_block(Staged::WITNESS);
        self.branch(empty, done, next);
        self.b.enter_open(Staged::WITNESS, next);
        let frame = self
            .b
            .raw_binary_imm(Staged::WITNESS, Binary::Add, top, -FRAME_BYTES);
        self.b.define_variable(Staged::WITNESS, self.top, frame);
        let flags = self.flags;
        let id = self.b.raw_load(Staged::WITNESS, Lane::I64, flags, frame, 0);
        let restores = self.compare_constant(Relation::Equal, id, RESTORE);
        self.branch(restores, restore, pop);
        self.b.enter_open(Staged::WITNESS, restore);
        let frame = self.top();
        self.write_back(frame);
        self.b.goto(Staged::WITNESS, pop, &[]);
        self.b.enter_open(Staged::WITNESS, done);
        self.b.define_variable(Staged::WITNESS, self.top, mark);
    }

    /// Moves the restore entries above `mark` down over it, in order, and drops the rest.
    fn keep_restores(&mut self, mark: M::Word) {
        let (scan, copy, step, done) = (
            self.b.new_block(Staged::WITNESS),
            self.b.new_block(Staged::WITNESS),
            self.b.new_block(Staged::WITNESS),
            self.b.new_block(Staged::WITNESS),
        );
        let (from, to) = (
            self.b.declare_variable(Staged::WITNESS, Lane::I64),
            self.b.declare_variable(Staged::WITNESS, Lane::I64),
        );
        let first = self
            .b
            .raw_binary_imm(Staged::WITNESS, Binary::Add, mark, FRAME_BYTES);
        self.b.define_variable(Staged::WITNESS, from, first);
        self.b.define_variable(Staged::WITNESS, to, mark);
        self.b.goto(Staged::WITNESS, scan, &[]);
        self.b.enter_open(Staged::WITNESS, scan);
        let (source, top) = (self.b.read_variable(Staged::WITNESS, from), self.top());
        let finished = self.compare(Relation::Equal, source, top);
        let next = self.b.new_block(Staged::WITNESS);
        self.branch(finished, done, next);
        self.b.enter_open(Staged::WITNESS, next);
        let flags = self.flags;
        let id = self
            .b
            .raw_load(Staged::WITNESS, Lane::I64, flags, source, 0);
        let restores = self.compare_constant(Relation::Equal, id, RESTORE);
        self.branch(restores, copy, step);
        self.b.enter_open(Staged::WITNESS, copy);
        self.copy_restore(from, to);
        self.b.goto(Staged::WITNESS, step, &[]);
        self.b.enter_open(Staged::WITNESS, step);
        self.advance_past_entry(from);
        self.b.goto(Staged::WITNESS, scan, &[]);
        self.b.enter_open(Staged::WITNESS, done);
        let kept = self.b.read_variable(Staged::WITNESS, to);
        self.b.define_variable(Staged::WITNESS, self.top, kept);
    }
}

impl<M: RegexpMachine> NativeLook for Emit<'_, M> {
    fn set_look_mark(&mut self, key: u32, mark: M::Word) {
        let variable = self.mark_variable(key);
        self.b.define_variable(Staged::WITNESS, variable, mark);
    }

    fn look_mark(&mut self, key: u32) -> M::Word {
        let variable = self.mark_variable(key);
        self.b.read_variable(Staged::WITNESS, variable)
    }

    fn push_look_fail(&mut self, pc: u32, position: M::Word) {
        let zero = self.constant(0);
        self.push_resume(Resume::LookFail(pc), position, zero);
    }

    fn look_position(&mut self, mark: M::Word) -> M::Word {
        let flags = self.flags;
        self.b
            .raw_load(Staged::WITNESS, Lane::I64, flags, mark, FIRST_OPERAND)
    }
}
