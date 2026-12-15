//! Held words: a stage word the edge proved holds a fact. `Held<F, W>` is the one token a row's proof consumes
//! (`Int32::by_fact`, `Float64::by_fact`, `Shaped::by_fact`, `Viewed::by_fact` in the runtime's `staged/proof.rs`).
//! It carries its word, so a token made for one word cannot prove another, and it is linear: no `Clone`, no `Copy`.
//!
//! The provers below mint one from the evidence the analysis or the specializer holds, a `Type` or a `Representation`.
//! The other mints take the evidence of their kind, and the runtime has no other way to mint a `Held`:
//! - `Held::from_test`: a predicate of this crate ran on the word (`Tested::of_raw`).
//! - `Held::from_dependency`: a site fact the runtime holds under a registered code dependency (`Proven<SiteFact>`).
//! - `Held::pinned`: a fixed home, a register or place the specializer pinned to one representation (`Pinned`).

use core::marker::PhantomData;

use crate::fact::{DirectObject, Int32, Number, Word};
use crate::id::ShapeId;
use crate::proof::Proven;
use crate::site::SiteFact;
use crate::types::{Representation, Type};

/// Evidence that the edge's predicate for `F` holds of `word`. Its only constructor, `of_raw`, runs the predicate, so a
/// `Tested` names a word a test of this crate decided.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tested<F> {
    word: u64,
    fact: PhantomData<F>,
}

impl<F: Word> Tested<F> {
    /// The evidence that `F` holds of `word`, when the predicate decides it.
    #[must_use]
    #[inline(always)]
    pub fn of_raw(word: u64) -> Option<Self> {
        F::holds(word).then_some(Self { word, fact: PhantomData })
    }
}

/// Evidence of a fixed home: the specializer pinned the register or place to one representation, which the edge maps
/// to the fact it holds. Each constructor is one pinned representation, and no other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pinned<F> {
    fact: PhantomData<F>,
}

impl Pinned<Int32> {
    /// An int place or an int register: `Representation::Int32`, and the `Int64` homes the int rows read as int32.
    #[must_use]
    #[inline(always)]
    pub const fn int32() -> Self {
        Self { fact: PhantomData }
    }
}

impl Pinned<Number> {
    /// A binary64 register: `Representation::Float64`.
    #[must_use]
    #[inline(always)]
    pub const fn float64() -> Self {
        Self { fact: PhantomData }
    }
}

/// A stage word `W` that holds the fact `F`. The field is private: a word becomes one only through a prover or one of the mints above.
#[must_use = "a held word proves one row; move it into the row that consumes it"]
#[derive(Debug, PartialEq, Eq)]
pub struct Held<F, W> {
    word: W,
    fact: PhantomData<F>,
}

impl<F, W> Held<F, W> {
    #[inline(always)]
    const fn new(word: W) -> Self {
        Self {
            word,
            fact: PhantomData,
        }
    }

    /// The one token a mint of this module makes: each mint below checks its evidence before it calls this.
    #[inline(always)]
    pub(crate) fn tested(word: W) -> Self {
        Self::new(word)
    }

    /// The word, moved out: the proof is consumed.
    #[inline(always)]
    pub fn into_word(self) -> W {
        self.word
    }
}

impl<F> Held<F, u64> {
    /// The token for `word` when the test evidence `tested` was run on that same word; `None` for another word.
    #[inline(always)]
    pub fn from_test(word: u64, tested: Tested<F>) -> Option<Self> {
        (tested.word == word).then(|| Self::tested(word))
    }
}

impl<F, W> Held<F, W> {
    /// The token for `word`, which a code dependency holds: the dependency was registered under `proof`, and it retires
    /// the code the moment the fact stops holding.
    #[inline(always)]
    pub fn from_dependency(word: W, _proof: &Proven<SiteFact>) -> Self {
        Self::tested(word)
    }
    /// The token for `word`, a fixed home the specializer pinned to the representation `pinned` names.
    #[inline(always)]
    pub fn pinned(word: W, _pinned: Pinned<F>) -> Self {
        Self::tested(word)
    }
}

/// The int32 `word` the analysis proved an int32 (its type is a subtype of `Type::INT32`).
#[inline]
pub fn int32_of_type<W>(ty: Type, word: W) -> Option<Held<Int32, W>> {
    ty.is_subtype(Type::INT32).then(|| Held::new(word))
}

/// The int32 `word` the specializer holds unboxed as an int32 (`Representation::Int32`).
#[inline]
pub fn int32_of_representation<W>(representation: Representation, word: W) -> Option<Held<Int32, W>> {
    (representation == Representation::Int32).then(|| Held::new(word))
}

/// The Number `word` the analysis proved a Number (its type is a subtype of `Type::NUMBER`).
#[inline]
pub fn number_of_type<W>(ty: Type, word: W) -> Option<Held<Number, W>> {
    ty.is_subtype(Type::NUMBER).then(|| Held::new(word))
}

/// The binary64 `word` the specializer holds unboxed as a binary64 (`Representation::Float64`).
#[inline]
pub fn number_of_representation<W>(representation: Representation, word: W) -> Option<Held<Number, W>> {
    (representation == Representation::Float64).then(|| Held::new(word))
}

/// The direct object `record` the analysis proved of one exact shape (`Type::object_shape`): that shape, and the fact.
#[inline]
pub fn object_of_type<W>(ty: Type, record: W) -> Option<(ShapeId, Held<DirectObject, W>)> {
    ty.object_shape().map(|shape| (shape, Held::new(record)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::encoding::ValueLayout;

    #[test]
    fn a_test_mints_a_token_only_for_the_word_it_ran_on() {
        let word = ValueLayout::INT_TAG;
        let tested = Tested::<Int32>::of_raw(word).expect("an int32 word");
        assert!(Held::from_test(word, tested).is_some());
        assert!(Held::from_test(0.5f64.to_bits(), tested).is_none());
        assert!(Tested::<Int32>::of_raw(0.5f64.to_bits()).is_none());
    }
}
