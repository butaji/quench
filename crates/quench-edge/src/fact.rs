//! The value facts: each marker is a `Fact` over the raw word, and its `holds` is the predicate that decides it.
//! The markers and their checks live here, so a core crate names a `Proven<Int32>` and never runs the check.

use crate::predicate;
use crate::proof::{Fact, Holds, sealed::Sealed};

/// The word is an int32.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Int32;
/// The word is a Number: an int32 or a binary64.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Number;
/// The word is a direct string record (not a rope or heap string).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Str;
/// The word is a direct object-family record that is not callable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Object;
/// The word is a direct function record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Function;

/// Each value marker is a fact over the raw word: its `Holds` is the one predicate that decides it.
macro_rules! word_fact {
    ($($marker:ident => $predicate:ident),* $(,)?) => {$(
        impl Sealed for $marker {}
        impl Fact for $marker {
            type Subject = u64;
        }
        impl Holds for $marker {
            fn holds(self, raw: &u64) -> bool {
                predicate::$predicate(*raw)
            }
        }
    )*};
}

word_fact!(Int32 => int32, Number => number, Str => string, Object => object, Function => function);
