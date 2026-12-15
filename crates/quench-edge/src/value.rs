//! The value word, typed by the fact it carries. A `Value<F>` is a raw word and a phantom fact: holding one is the proof
//! that `F` holds of its word. The only ways in are `Value::from_raw` (every word is `Any`) and `Value::prove`, which
//! checks a fact; the only way down is `narrow`, a pattern match over the facts a word can have. Widening is `From`.

use core::marker::PhantomData;

use crate::family::record_index;
use crate::fact::{Any, DirectObject, Function, Int32, Number, Object, Str, Weaker, Word};
use crate::read::is_double;

/// A raw value word with the fact `F` about it. `repr(transparent)`: it is the word at runtime.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct Value<F: Word = Any> {
    word: u64,
    fact: PhantomData<F>,
}

impl Value<Any> {
    /// The edge entry: any word is `Any`.
    #[inline(always)]
    pub const fn from_raw(word: u64) -> Self {
        Self::new(word)
    }
}

impl<F: Word> Value<F> {
    /// Private: the only constructors are the checked ones in this module.
    #[inline(always)]
    const fn new(word: u64) -> Self {
        Self { word, fact: PhantomData }
    }

    /// The raw word.
    #[inline(always)]
    pub const fn word(self) -> u64 {
        self.word
    }

    /// The word as the fact `F`, when `F` holds of it. `None` is "not proven": the caller takes its slow path.
    #[must_use]
    #[inline(always)]
    pub fn prove(value: Value<Any>) -> Option<Self> {
        F::holds(value.word).then(|| Self::new(value.word))
    }
}

impl Value<Number> {
    /// The proven Number as a binary64: an int32 widened, a double as its bits. The int32 payload is the low 32 bits,
    /// as `Value::as_int` reads it.
    #[inline(always)]
    pub fn to_f64(self) -> f64 {
        if Int32::holds(self.word) {
            f64::from(self.word as u32 as i32)
        } else {
            f64::from_bits(self.word)
        }
    }
}

impl Value<DirectObject> {
    /// The record index of the proven object reference (`family::direct_index` for `Family::Object`).
    #[inline(always)]
    pub fn record(self) -> u32 {
        record_index(self.word)
    }
}

/// `narrow`'s result: one variant per fact a word can narrow to, each carrying its proof.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Narrowed {
    Int32(Value<Int32>),
    Double(Value<Number>),
    Str(Value<Str>),
    Object(Value<Object>),
    Function(Value<Function>),
    Other(Value<Any>),
}

/// The narrowing rows, tried in order: a word's predicate, then the variant it lifts to. The first row that holds wins,
/// so `Double` (a Number that is not an int32) comes after `Int32`.
const NARROWING: [(fn(u64) -> bool, fn(u64) -> Narrowed); 5] = [
    (Int32::holds, |word| Narrowed::Int32(Value::new(word))),
    (is_double, |word| Narrowed::Double(Value::new(word))),
    (Str::holds, |word| Narrowed::Str(Value::new(word))),
    (Object::holds, |word| Narrowed::Object(Value::new(word))),
    (Function::holds, |word| Narrowed::Function(Value::new(word))),
];

/// The most specific fact of `value`, as the variant that carries its proof.
#[must_use]
#[inline(always)]
pub fn narrow(value: Value<Any>) -> Narrowed {
    let word = value.word;
    NARROWING
        .iter()
        .find(|(holds, _)| holds(word))
        .map_or(Narrowed::Other(value), |(_, lift)| lift(word))
}

impl<F: Word> Value<F> {
    /// Widening is free and total: a word with fact `F` has every fact `G` with `F: Weaker<G>` (`fact::Weaker`).
    /// Narrowing has no method: it goes only through `prove` and `narrow`.
    #[inline(always)]
    pub fn widen<G: Word>(self) -> Value<G>
    where
        F: Weaker<G>,
    {
        Value::new(self.word)
    }
}
