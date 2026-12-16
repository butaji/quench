//! The guards of a tagged word that take more than one test: a Number read in the ordered form
//! that `ORDERED_FIRST` stages use, and the ToInt32 of a Boolean, a nullish word or a Number.

use super::*;

impl<W: Copy> Proved<W, tag::Float64> {
    /// The Number guard of an `ORDERED_FIRST` stage: the word, read as a binary64, is ordered only
    /// when it holds a double's bits, so that test comes first; the int tag and the miss follow.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn guard_ordered_first<S: NumericStage<Word = W>>(
        stage: &mut S,
        tagged: W,
        miss: S::Miss,
    ) -> Option<Self> {
        let number = stage.f64_from_bits(tagged);
        let ordered = stage.float_eq(number, number);
        stage
            .choose_leaving(
                ordered,
                #[cfg_attr(not(quench_unoptimized), inline(always))]
                move |_| Some(number),
                #[cfg_attr(not(quench_unoptimized), inline(always))]
                move |stage| {
                    let (double, int) = super::super::value::number_classes(stage, tagged);
                    stage.choose_leaving(
                        int,
                        #[cfg_attr(not(quench_unoptimized), inline(always))]
                        move |stage| {
                            let low = stage.narrow(tagged);
                            Some(stage.i32_to_f64(low))
                        },
                        #[cfg_attr(not(quench_unoptimized), inline(always))]
                        move |stage| {
                            stage.guard(double, miss)?;
                            Some(number)
                        },
                    )
                },
            )
            .map(Proved::new_proved)
    }
}

impl<W: Copy> Proved<W, tag::Int32> {
    /// ToInt32 of a Boolean word: its low bit, so `true` is 1 and `false` is 0.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn truncating_bit<S: NumericStage<Word = W>>(stage: &mut S, tagged: W) -> Option<W> {
        let bit = stage.and_imm(tagged, 1u64);
        Some(stage.narrow(bit))
    }

    /// ToInt32 of a nullish word, which is 0 (`ToNumber` gives NaN for `undefined` and +0 for
    /// `null`, so `x | 0` of a hole), else of a Number: its guard, then `NumericStage::to_int32`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn truncating_nullish<S: NumericStage<Word = W>>(
        stage: &mut S,
        tagged: W,
        nullish: S::Cond,
        miss: S::Miss,
        edge: &FactEdge<'_>,
    ) -> Option<W>
    where
        S::Miss: Copy,
    {
        stage.choose_leaving(
            nullish,
            #[cfg_attr(not(quench_unoptimized), inline(always))]
            |stage| {
                let zero = stage.constant(0);
                Some(stage.narrow(zero))
            },
            #[cfg_attr(not(quench_unoptimized), inline(always))]
            |stage| {
                let number = Float64::guard(stage, tagged, miss, edge)?;
                stage.to_int32(number.word(), miss)
            },
        )
    }
}
