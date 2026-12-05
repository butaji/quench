//! The immediate operations a tag test is written in: a `Stage` is one, and so is a `MachineScalar`
//! through `MachineTags`, whose comparisons are flag words.
use super::super::Stage;
use super::super::machine::{Binary, MachineScalar, Relation};

/// The immediate operations a tag test is written in. A `Stage` is one (its words and conditions);
/// a `MachineScalar` is one through `MachineTags`, whose comparisons are 0-or-1 flag words. Each tag
/// test is written once over this, so a layout change is one definition for every stage and machine.
pub trait TagOps {
    type Word: Copy;
    /// A comparison's result: a condition at a stage, a flag word at a machine.
    type Flag: Copy;
    fn and_imm(&mut self, a: Self::Word, imm: u64) -> Self::Word;
    fn shr_imm(&mut self, a: Self::Word, shift: u64) -> Self::Word;
    fn add_imm(&mut self, a: Self::Word, imm: u64) -> Self::Word;
    fn eq_imm(&mut self, a: Self::Word, imm: u64) -> Self::Flag;
    fn ugt_imm(&mut self, a: Self::Word, imm: u64) -> Self::Flag;
}

/// Every stage is a `TagOps` through its own immediate operations: a `u64` operand converts to the
/// stage's `Imm` (`From<u64>`), so the stage receives the same constant it received before.
impl<S: Stage> TagOps for S {
    type Word = S::Word;
    type Flag = S::Cond;
    #[inline(always)]
    fn and_imm(&mut self, a: S::Word, imm: u64) -> S::Word {
        Stage::and_imm(self, a, imm)
    }
    #[inline(always)]
    fn shr_imm(&mut self, a: S::Word, shift: u64) -> S::Word {
        Stage::shr_imm(self, a, shift)
    }
    #[inline(always)]
    fn add_imm(&mut self, a: S::Word, imm: u64) -> S::Word {
        Stage::add_imm(self, a, imm)
    }
    #[inline(always)]
    fn eq_imm(&mut self, a: S::Word, imm: u64) -> S::Cond {
        Stage::eq_imm(self, a, imm)
    }
    #[inline(always)]
    fn ugt_imm(&mut self, a: S::Word, imm: u64) -> S::Cond {
        Stage::ugt_imm(self, a, imm)
    }
}

/// A `MachineScalar` read as a `TagOps`: its words are its words, and a comparison is its flag word.
/// The immediate is the `i64` with the same bits as the `u64` operand.
pub(super) struct MachineTags<'a, M>(pub(super) &'a mut M);

impl<M: MachineScalar> TagOps for MachineTags<'_, M> {
    type Word = M::Word;
    type Flag = M::Word;
    #[inline(always)]
    fn and_imm(&mut self, a: M::Word, imm: u64) -> M::Word {
        self.0.raw_binary_imm(Binary::And, a, imm as i64)
    }
    #[inline(always)]
    fn shr_imm(&mut self, a: M::Word, shift: u64) -> M::Word {
        self.0
            .raw_binary_imm(Binary::ShiftRightUnsigned, a, shift as i64)
    }
    #[inline(always)]
    fn add_imm(&mut self, a: M::Word, imm: u64) -> M::Word {
        self.0.raw_binary_imm(Binary::Add, a, imm as i64)
    }
    #[inline(always)]
    fn eq_imm(&mut self, a: M::Word, imm: u64) -> M::Word {
        self.0.raw_compare_imm(Relation::Equal, a, imm as i64)
    }
    #[inline(always)]
    fn ugt_imm(&mut self, a: M::Word, imm: u64) -> M::Word {
        self.0
            .raw_compare_imm(Relation::UnsignedGreater, a, imm as i64)
    }
}
