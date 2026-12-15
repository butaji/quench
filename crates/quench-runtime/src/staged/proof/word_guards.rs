//! Int32 and Float64 proofs read from a machine word: the interpreter's checked forms, the pair and
//! exact conversions a stencil or a specializer takes.

use super::super::machine::Staged;
use super::*;

#[cfg(not(stencil_build))]
impl Proved<u64, tag::Int32> {
    /// `guard` at the interpreter's stage: a tagged value's int32; `None` where it holds none.
    #[inline(always)]
    pub fn checked(value: crate::Value, edge: &FactEdge<'_>) -> Option<Self> {
        Self::guard(
            &mut super::super::Concrete::new(),
            value.to_bits(),
            (),
            edge,
        )
    }
}

#[cfg(not(stencil_build))]
impl Proved<u64, tag::Int32> {
    /// `guard` lowered to a value's two dwords, for a frame that reads them in memory: the tag
    /// dword compared alone (`cmp dword [..+4], imm`), the value dword loaded only past it. An int
    /// word's high dword is exactly `INT_TAG_HIGH` (its payload is 32 bits), so this is `guard`.
    #[inline]
    pub fn guard_halves(
        high: u32,
        low: impl FnOnce() -> u32,
        _edge: &FactEdge<'_>,
    ) -> Option<Self> {
        (high == crate::value::INT_TAG_HIGH).then(|| Proved::new_proved(u64::from(low())))
    }
}

/// The guards lowered to the machine word, for a frame that holds plain `u64`s (a stencil's places).
impl Proved<u64, tag::Int32> {
    /// `guard` of two tagged words in one test: their high dwords are both exactly the int tag's
    /// (an int word's payload is 32 bits), tested as `(x ^ tag) | (y ^ tag)` shifted, for a row
    /// that takes both operands as int32s.
    #[inline(always)]
    pub fn guard_pair(x: u64, y: u64, _edge: &FactEdge<'_>) -> Option<(Self, Self)> {
        let tag = super::super::value::INT_TAG_WORD;
        (((x ^ tag) | (y ^ tag)) >> u32::BITS == 0).then(|| {
            (
                Proved::new_proved(u64::from(x as u32)),
                Proved::new_proved(u64::from(y as u32)),
            )
        })
    }
    /// The int32 a proved binary64 is exactly, by the projection's own truncation `truncate` (a
    /// stencil's `cvttsd2si`): its value converted back has the same bits (no fraction, no -0, in
    /// range). The round trip is the test, so any `truncate` gives a sound answer.
    #[inline(always)]
    pub fn exact_by(
        number: Float64<u64>,
        truncate: impl FnOnce(f64) -> i32,
        _edge: &FactEdge<'_>,
    ) -> Option<Self> {
        let int = truncate(f64::from_bits(number.word()));
        (f64::from(int).to_bits() == number.word())
            .then_some(Proved::new_proved(u64::from(int as u32)))
    }
    /// ToInt32 of a proved binary64 whose truncation is exact (`value::exact_uint32`), else `None`.
    #[inline(always)]
    pub fn exact_truncation(number: Float64<u64>, _edge: &FactEdge<'_>) -> Option<Self> {
        crate::value::exact_uint32(f64::from_bits(number.word()))
            .map(|uint32| Proved::new_proved(u64::from(uint32)))
    }
}

#[cfg(not(stencil_build))]
impl Proved<u64, tag::Float64> {
    /// `guard` at the interpreter's stage: a tagged value's Number; `None` where it is none.
    #[inline(always)]
    pub fn checked(value: crate::Value, edge: &FactEdge<'_>) -> Option<Self> {
        Self::guard(
            &mut super::super::Concrete::new(),
            value.to_bits(),
            (),
            edge,
        )
    }
}

/// The guards a machine-word stage (a specializer's) runs on numbers it holds unboxed.
impl<W: Copy> Proved<W, tag::Int32> {
    /// The int32 a proved binary64 is exactly (`value::exact_int32`: no fraction, no -0, in
    /// range), else leave at `miss`.
    #[inline]
    pub fn exact<S>(
        stage: &mut S,
        number: Float64<W>,
        miss: <S as Stage>::Miss,
        _edge: &FactEdge<'_>,
    ) -> Option<Self>
    where
        S: NumericStage<Word = W, Cond = W> + super::super::machine::MachineScalar<Word = W>,
    {
        let (int, exact) = super::super::value::exact_int32(stage, number.word());
        stage.guard(exact, miss)?;
        Some(Proved::new_proved(int))
    }
    /// The int32 a signed 64-bit integer word is, where the word fits one, else leave at `miss`.
    #[inline]
    pub fn of_long<S>(
        stage: &mut S,
        word: W,
        miss: <S as Stage>::Miss,
        _edge: &FactEdge<'_>,
    ) -> Option<Self>
    where
        S: NumericStage<Word = W, Cond = W> + super::super::machine::MachineScalar<Word = W>,
    {
        use super::super::machine::{Lane, Relation, Unary};
        let int = stage.raw_unary(Staged::WITNESS, Unary::Narrow(Lane::I32), word);
        let widened = stage.raw_unary(Staged::WITNESS, Unary::SignExtend(Lane::I64), int);
        let fits = stage.raw_compare(Staged::WITNESS, Relation::Equal, widened, word);
        stage.guard(fits, miss)?;
        Some(Proved::new_proved(int))
    }
}
