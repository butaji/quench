//! `MatchStage` on the emitter: the matcher's operations of `quench_regexp::backtrack::matcher`
//! as Cranelift IR over an ASCII subject. A position or unit is an `i64` value, a flag an `i8`
//! one, and a guarded operation a pair of blocks that join on the flag.
use crate::staged::machine::Staged;
use super::{Emit, RegexpMachine};
use crate::staged::machine::{Binary, Extend, Lane, Relation};
use quench_regexp::backtrack::UnitTest;
use quench_regexp::backtrack::matcher::MatchStage;
use quench_regexp::backtrack::native::{CASE_BIT, NATIVE_ASCII_UNITS};

/// The bits of a mask word, and the mask of a shift within one.
const WORD_BITS: i64 = 64;
const WORD_SHIFT_MASK: i64 = WORD_BITS - 1;
/// The words of a mask of the ASCII units.
const MASK_WORDS: usize = (NATIVE_ASCII_UNITS as i64 / WORD_BITS) as usize;

impl<M: RegexpMachine> Emit<'_, M> {
    /// Bit `byte` of the 128-bit `mask`.
    pub(super) fn in_mask(&mut self, mask: [u64; MASK_WORDS], byte: M::Word) -> M::Word {
        let low = self.constant(mask[0] as i64);
        let high = self.constant(mask[1] as i64);
        let below = self.compare_constant(Relation::UnsignedLess, byte, WORD_BITS);
        let word = self.b.raw_select(Staged::WITNESS, below, low, high);
        let shift = self.b.raw_binary_imm(Staged::WITNESS, Binary::And, byte, WORD_SHIFT_MASK);
        let bit = self.b.raw_binary(Staged::WITNESS, Binary::ShiftRightUnsigned, word, shift);
        let bit = self.b.raw_binary_imm(Staged::WITNESS, Binary::And, bit, 1);
        self.compare_constant(Relation::NotEqual, bit, 0)
    }

    /// Whether `byte` lies in `first..=last`.
    pub(super) fn in_range(&mut self, byte: M::Word, (first, last): (u32, u32)) -> M::Word {
        if first == last {
            return self.compare_constant(Relation::Equal, byte, i64::from(first));
        }
        let offset = self.b.raw_binary_imm(Staged::WITNESS, Binary::Add, byte, -i64::from(first));
        self.compare_constant(Relation::UnsignedLess, offset, i64::from(last - first) + 1)
    }

    /// The pair of the loop's two runs one word on: the next element of each.
    fn advance_pair(&mut self, (expected, actual): (M::Word, M::Word)) -> (M::Word, M::Word) {
        (
            self.b.raw_binary_imm(Staged::WITNESS, Binary::Add, expected, 1),
            self.b.raw_binary_imm(Staged::WITNESS, Binary::Add, actual, 1),
        )
    }
}

quench_stack::projection!([M: RegexpMachine] Emit<'_, M> => Emit);

impl<M: RegexpMachine> MatchStage for Emit<'_, M> {
    type Pos = M::Word;
    type Unit = M::Word;
    type Flag = M::Word;
    type Test = UnitTest;

    fn length(&mut self) -> M::Word {
        self.length
    }

    fn at_start(&mut self, position: M::Word) -> M::Word {
        self.compare_constant(Relation::Equal, position, 0)
    }

    fn equal(&mut self, left: M::Word, right: M::Word) -> M::Word {
        self.compare(Relation::Equal, left, right)
    }

    fn before(&mut self, left: M::Word, right: M::Word) -> M::Word {
        self.compare(Relation::UnsignedLess, left, right)
    }

    fn offset(&mut self, position: M::Word, delta: isize) -> M::Word {
        self.b.raw_binary_imm(Staged::WITNESS, Binary::Add, position, delta as i64)
    }

    fn unit_at(&mut self, index: M::Word) -> M::Word {
        let address = self.b.raw_binary(Staged::WITNESS, Binary::Add, self.bytes, index);
        self.b
            .raw_load_extended(Staged::WITNESS, Lane::I8, Extend::Zero, Lane::I64, self.flags, address, 0)
    }

    /// An ASCII subject's unit: a literal at or past 128 matches none, a set by its ASCII mask.
    fn passes(&mut self, unit: M::Word, test: UnitTest) -> M::Word {
        match test {
            UnitTest::Exact(expected) if expected < NATIVE_ASCII_UNITS => {
                self.compare_constant(Relation::Equal, unit, i64::from(expected))
            }
            UnitTest::Exact(_) => self.b.raw_const(Staged::WITNESS, Lane::I8, 0),
            UnitTest::Set(set) => self.in_mask(self.plan.masks[set as usize], unit),
        }
    }

    /// The ranges' ASCII part: an ASCII subject holds no other unit.
    fn in_ranges(&mut self, unit: M::Word, ranges: &[(u32, u32)]) -> M::Word {
        // Two or more ranges (`\w`, which `\b` reads twice) are one test of their mask.
        if ranges.len() > 1 {
            let mut mask = [0u64; MASK_WORDS];
            for &(first, last) in ranges
                .iter()
                .filter(|(first, _)| *first < NATIVE_ASCII_UNITS)
            {
                for unit in first..=last.min(NATIVE_ASCII_UNITS - 1) {
                    mask[(unit as i64 / WORD_BITS) as usize] |=
                        1 << (unit as i64 & WORD_SHIFT_MASK);
                }
            }
            return self.in_mask(mask, unit);
        }
        let mut found = self.b.raw_const(Staged::WITNESS, Lane::I8, 0);
        for &(first, last) in ranges
            .iter()
            .filter(|(first, _)| *first < NATIVE_ASCII_UNITS)
        {
            let hit = self.in_range(unit, (first, last.min(NATIVE_ASCII_UNITS - 1)));
            found = self.b.raw_binary(Staged::WITNESS, Binary::Or, found, hit);
        }
        found
    }

    fn unit_equal(&mut self, left: M::Word, right: M::Word) -> M::Word {
        self.compare(Relation::Equal, left, right)
    }

    /// The ASCII fold of `unit`: a unit the folding table marks loses its case bit.
    fn fold_unit(&mut self, unit: M::Word, unicode: bool) -> M::Word {
        let folds = self.in_mask(self.plan.folds[usize::from(unicode)], unit);
        let cleared = self.b.raw_binary_imm(Staged::WITNESS, Binary::And, unit, !i64::from(CASE_BIT));
        self.b.raw_select(Staged::WITNESS, folds, cleared, unit)
    }

    /// A block loop: `more` is tested at `index`, which moves on by `delta` while it holds,
    /// and the loop exits at the index where it fails.
    fn scan_while(
        &mut self,
        start: M::Word,
        delta: isize,
        mut more: impl FnMut(&mut Self, M::Word) -> M::Word,
    ) -> M::Word {
        let (head, exit) = (self.b.new_block(Staged::WITNESS), self.b.new_block(Staged::WITNESS));
        let index = self.b.block_parameter(Staged::WITNESS, head, Lane::I64);
        let stop = self.b.block_parameter(Staged::WITNESS, exit, Lane::I64);
        self.b.goto(Staged::WITNESS, head, &[start]);
        self.b.enter_open(Staged::WITNESS, head);
        let flag = more(self, index);
        let next = self.b.raw_binary_imm(Staged::WITNESS, Binary::Add, index, delta as i64);
        self.b.branch_if(Staged::WITNESS, flag, (head, &[next]), (exit, &[index]));
        self.b.enter_open(Staged::WITNESS, exit);
        stop
    }

    /// A block loop over the pairs from `pairs` on: `step` must hold at each one before the
    /// first of them reaches `end`, the loop branching out where it fails.
    fn all_pairs(
        &mut self,
        (from, at): (M::Word, M::Word),
        end: M::Word,
        mut step: impl FnMut(&mut Self, (M::Word, M::Word)) -> M::Word,
    ) -> M::Word {
        let (head, body, next, done) = (
            self.b.new_block(Staged::WITNESS),
            self.b.new_block(Staged::WITNESS),
            self.b.new_block(Staged::WITNESS),
            self.b.new_block(Staged::WITNESS),
        );
        let (expected, actual) = (
            self.b.block_parameter(Staged::WITNESS, head, Lane::I64),
            self.b.block_parameter(Staged::WITNESS, head, Lane::I64),
        );
        let same = self.b.block_parameter(Staged::WITNESS, done, Lane::I8);
        let (held, failed) = (self.b.raw_const(Staged::WITNESS, Lane::I8, 1), self.b.raw_const(Staged::WITNESS, Lane::I8, 0));
        self.b.goto(Staged::WITNESS, head, &[from, at]);
        self.b.enter_open(Staged::WITNESS, head);
        let inside = self.compare(Relation::UnsignedLess, expected, end);
        self.b.branch_if(Staged::WITNESS, inside, (body, &[]), (done, &[held]));
        self.b.enter_open(Staged::WITNESS, body);
        let flag = step(self, (expected, actual));
        self.b.branch_if(Staged::WITNESS, flag, (next, &[]), (done, &[failed]));
        self.b.enter_open(Staged::WITNESS, next);
        let (expected, actual) = self.advance_pair((expected, actual));
        self.b.goto(Staged::WITNESS, head, &[expected, actual]);
        self.b.enter_open(Staged::WITNESS, done);
        same
    }

    /// The complement of a comparison is the opposite comparison, which a branch fuses with.
    fn not(&mut self, flag: M::Word) -> M::Word {
        self.b
            .compare_complement(Staged::WITNESS, flag)
            .unwrap_or_else(|| self.b.raw_binary_imm(Staged::WITNESS, Binary::Xor, flag, 1))
    }

    fn differ(&mut self, left: M::Word, right: M::Word) -> M::Word {
        self.compare(Relation::NotEqual, left, right)
    }

    fn guarded(&mut self, condition: M::Word, then: impl FnOnce(&mut Self) -> M::Word) -> M::Word {
        let (run, done) = (self.b.new_block(Staged::WITNESS), self.b.new_block(Staged::WITNESS));
        let outcome = self.b.block_parameter(Staged::WITNESS, done, Lane::I8);
        let none = self.b.raw_const(Staged::WITNESS, Lane::I8, 0);
        self.b.branch_if(Staged::WITNESS, condition, (run, &[]), (done, &[none]));
        self.b.enter_open(Staged::WITNESS, run);
        let held = then(self);
        self.b.goto(Staged::WITNESS, done, &[held]);
        self.b.enter_open(Staged::WITNESS, done);
        outcome
    }

    fn or_else(&mut self, first: M::Word, otherwise: impl FnOnce(&mut Self) -> M::Word) -> M::Word {
        let (probe, done) = (self.b.new_block(Staged::WITNESS), self.b.new_block(Staged::WITNESS));
        let outcome = self.b.block_parameter(Staged::WITNESS, done, Lane::I8);
        self.b.branch_if(Staged::WITNESS, first, (done, &[first]), (probe, &[]));
        self.b.enter_open(Staged::WITNESS, probe);
        let held = otherwise(self);
        self.b.goto(Staged::WITNESS, done, &[held]);
        self.b.enter_open(Staged::WITNESS, done);
        outcome
    }
}
