//! The word facts: each marker is a `Word` fact over the raw word, and its `holds` is the predicate that decides it.
//! A word fact is carried by `Value<F>` (`value.rs`), never by `Proven`: a word has one representation, its value.
//! The markers, their checks and the widening table live here, so a core crate names a `Value<Int32>` and never runs
//! the check.

use crate::predicate;
use crate::proof::sealed::Sealed;

/// The top fact: every word has it. The edge's entry type (`Value::from_raw`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Any;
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
/// The word is a direct record of the object family (`Family::Object`): a plain object, whose record index
/// `Value::record` reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DirectObject;
/// A typed array's view: its element address and length were proved attached, unshared and of one kind. A fact of
/// the view's words, not of one word, so `Held<TypedView, (values, length)>` carries the pair.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TypedView;

/// A fact over the raw word. Sealed to this crate: the `holds` below is the only decision of each word fact.
pub trait Word: Sealed + Copy {
    /// Whether `raw` has this fact.
    fn holds(raw: u64) -> bool;
}

/// Each word fact is decided by one predicate of this crate.
macro_rules! word_fact {
    ($($marker:ident => $predicate:ident),* $(,)?) => {$(
        impl Sealed for $marker {}
        impl Word for $marker {
            #[inline(always)]
            fn holds(raw: u64) -> bool {
                predicate::$predicate(raw)
            }
        }
    )*};
}

word_fact!(
    Int32 => int32,
    Number => number,
    Str => string,
    Object => object,
    Function => function,
    DirectObject => direct_object,
);

impl Sealed for Any {}
impl Word for Any {
    #[inline(always)]
    fn holds(_raw: u64) -> bool {
        true
    }
}

/// The one type-level ordering of facts: `F: Weaker<G>` means every word with fact `F` has fact `G` (widening). Sealed,
/// and listed here as data: the table is the whole set of widenings, and `Value`'s `From` impl is the one function that
/// uses it. Re-exported by `quench_rows::lattice`, where the value-level `Lattice` order is defined.
pub trait Weaker<G: Word>: Word {}

macro_rules! weaker {
    ($($from:ident => [$($to:ident),*]);* $(;)?) => {$($(impl Weaker<$to> for $from {})*)*};
}

weaker! {
    Int32 => [Number, Any];
    Number => [Any];
    Str => [Any];
    Object => [Any];
    Function => [Any];
    DirectObject => [Object, Any];
}
