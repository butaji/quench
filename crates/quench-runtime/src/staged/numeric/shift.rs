//! Logical shifts of exact integers. A negative count reverses direction.
//! The machine masks shift counts, so the magnitude check precedes narrowing.
use super::{NumericStage, Stage};
use crate::staged::steps::Row;
use crate::staged::wasm::Width;
use crate::wasm::conversion::ScalarConversionOperator::ExtendI32Signed;
use crate::wasm::integer::I64BinaryOperator::ShiftLeft;

pub struct Shift<const LEFT: bool>;

impl<S: Stage, const LEFT: bool> Row<S> for Shift<LEFT> {
    type Input = (S::Word, S::Word);
    type Output = S::Word;
    type Effects = ();

    #[cfg_attr(stencil_build, inline(always))]
    #[cfg_attr(not(stencil_build), inline)]
    fn run(&self, stage: &mut S, (value, count): Self::Input, _: &mut ()) -> S::Word {
        let zero = stage.constant(0);
        let negative = stage.ugt_imm(count, i64::MAX as u64);
        let reversed = stage.sub(zero, count);
        let magnitude = stage.select(negative, reversed, count);
        let large = stage.ugt_imm(magnitude, u64::from(u64::BITS - 1));
        let bits = stage.and_imm(magnitude, u64::from(u64::BITS - 1));
        let left = stage.operate(ShiftLeft, Width::I64, value, bits);
        let right = stage.shr(value, bits);
        let shifted = if LEFT {
            stage.select(negative, right, left)
        } else {
            stage.select(negative, left, right)
        };
        stage.select(large, zero, shifted)
    }
}

impl<const LEFT: bool> Shift<LEFT> {
    /// Narrow only if the signed low word reconstructs the entire result.
    #[cfg_attr(stencil_build, inline(always))]
    #[cfg_attr(not(stencil_build), inline)]
    pub(super) fn checked<S: NumericStage>(
        self,
        stage: &mut S,
        value: S::Word,
        count: S::Word,
        miss: S::Miss,
    ) -> Option<S::Word> {
        let value = stage.convert(ExtendI32Signed, value);
        let count = stage.convert(ExtendI32Signed, count);
        let wide = self.run(stage, (value, count), &mut ());
        let low = stage.narrow(wide);
        let restored = stage.convert(ExtendI32Signed, low);
        let fits = stage.eq(wide, restored);
        stage.guard(fits, miss)?;
        Some(low)
    }

    #[cfg(not(stencil_build))]
    #[inline]
    pub(crate) fn exact(self, value: i64, count: i64) -> i64 {
        let mut stage = crate::staged::Concrete::new(std::ptr::null());
        self.run(&mut stage, (value as u64, count as u64), &mut ()) as i64
    }
}
