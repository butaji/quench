//! Held words: a stage word the edge proved holds a fact. `Held<F, W>` is the one token a row's proof consumes
//! (`Int32::by_fact`, `Float64::by_fact`, `Shaped::by_fact`, `Viewed::by_fact` in the runtime's `staged/proof.rs`).
//! It carries its word, so a token made for one word cannot prove another, and it is linear: no `Clone`, no `Copy`.
//!
//! The provers below mint one from the evidence the analysis or the specializer holds, a `Type` or a `Representation`.
//! `Held::tested` is the other mint: a word a stage test, a held code dependency or a fixed home established.

use core::marker::PhantomData;

use crate::fact::{DirectObject, Int32, Number};
use crate::id::ShapeId;
use crate::types::{Representation, Type};

/// A stage word `W` that holds the fact `F`. The field is private: a word becomes one only through a prover or `tested`.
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

    /// A word a stage established without a type or representation prover: a test the stage ran
    /// (`Shaped::of_guard`, `Viewed::of_guard`), a code dependency it holds (`HeldShapes::hold`), or a home the
    /// specializer fixed statically (a pinned register, an operand form).
    #[inline(always)]
    pub fn tested(word: W) -> Self {
        Self::new(word)
    }

    /// The word, moved out: the proof is consumed.
    #[inline(always)]
    pub fn into_word(self) -> W {
        self.word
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
