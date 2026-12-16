//! One pure floating row. An operand can be a register, a proven
//! floating word, or the result of an earlier row. Mapping resolves
//! those references without changing the operation or operand order.
use super::{NumberArithmetic, NumericStage};
use crate::staged::{Float64, math::FloatUnary, steps::Row};

#[derive(Clone, Copy)]
pub(in crate::staged) enum Floating<T> {
    Pair(NumberArithmetic, [T; 2]),
    Unary(FloatUnary, T),
}

impl<T> Floating<T> {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::staged) fn map<U>(self, mut resolve: impl FnMut(T) -> U) -> Floating<U> {
        match self {
            Self::Pair(op, [a, b]) => Floating::Pair(op, [resolve(a), resolve(b)]),
            Self::Unary(op, input) => Floating::Unary(op, resolve(input)),
        }
    }
}

impl<S: NumericStage> Row<S> for Floating<Float64<S::Word>> {
    type Input = ();
    type Output = Float64<S::Word>;
    type Effects = ();

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn run(&self, stage: &mut S, (): (), _: &mut ()) -> Self::Output {
        Float64::of_row(match *self {
            Self::Pair(op, [a, b]) => stage.float_arithmetic(op, a.word(), b.word()),
            Self::Unary(op, a) => stage.float_unary(op, a.word()),
        })
    }
}
