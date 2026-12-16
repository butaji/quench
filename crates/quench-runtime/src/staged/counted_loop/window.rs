//! The two-half count of a counted loop, shared by the rows that hold an i64 count in the private loop window. The
//! count is split into two unboxed i32 words (low word first), and a step decrements it across the halves with a
//! borrow, so the count is exact over its whole u64 range. The rows are generic over the stage: any i64 word the
//! staged step holds counts the same way.
use super::*;
use crate::staged::host_rows::spelling;
use crate::staged::steps::Row;
use crate::wasm::conversion::ScalarConversionOperator as Convert;

/// Where a counted row writes an observed spelling of its limit, when the source keeps one.
pub(super) struct Output<W>(pub(super) Option<W>);

impl<W: Copy> Output<W> {
    pub(super) fn observe<const FLOAT: bool, S: NumericStage<Word = W>>(&self, stage: &mut S, word: W) {
        if let Some(buffer) = self.0 {
            spelling::write::<FLOAT, _>(stage, buffer, word);
        }
    }
}

/// An i64 count word, before it is split into halves.
pub(super) struct Remaining<W>(pub(super) W);

/// One iteration taken off the count held in two halves: the count less one.
pub(super) struct Decrement;

/// The count's two halves (low first), and whether the count is nonzero.
pub(super) struct Halves;

impl<S: NumericStage> Row<S> for Decrement {
    type Input = [S::Word; 2];
    type Output = Remaining<S::Word>;
    type Effects = Output<S::Word>;

    fn run(&self, s: &mut S, [lo, hi]: Self::Input, _: &mut Self::Effects) -> Self::Output {
        let lo = s.convert(Convert::ExtendI32Unsigned, lo);
        let hi = s.convert(Convert::ExtendI32Unsigned, hi);
        let high = s.mul_imm(hi, 1u64 << u32::BITS);
        let old = s.or(high, lo);
        let one = s.constant(1);
        Remaining(s.sub(old, one))
    }
}

impl<S: NumericStage> Row<S> for Halves {
    type Input = Remaining<S::Word>;
    type Output = ([S::Word; 2], S::Cond);
    type Effects = Output<S::Word>;

    fn run(&self, s: &mut S, Remaining(count): Self::Input, _: &mut Self::Effects) -> Self::Output {
        let high = s.shr_imm(count, u64::from(u32::BITS));
        let parts = [count, high].map(|part| s.convert(Convert::WrapI64, part));
        (parts, s.ne_imm(count, 0u64))
    }
}
