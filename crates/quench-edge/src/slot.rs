//! Slot classes: the class an object shape's slot records for the values it holds, and the exact class of a word.
//! A `Proven<SlotClass>` is minted once per word (`class_of`), and a store then compares classes as data, never
//! re-testing the word's tag.
//!
//! The class numbers are the runtime's `SlotType` discriminants; a const assert in `typed_ir::slot_type` checks
//! that they match. A class denotes a set of atoms (`ATOMS`), so "within" is one mask test.

use crate::encoding::{TAG_NULL, TAG_UNDEFINED};
use crate::family::{Family, direct_index};
use crate::predicate;
use crate::proof::{Fact, Holds, Proven, check, proven, sealed::Sealed};
use crate::read::{as_bool, is_double};

/// The class numbers, one per `SlotType` discriminant.
pub mod class {
    pub const NONE: u8 = 0;
    pub const INT32: u8 = 1;
    pub const NUMBER: u8 = 2;
    pub const NULL: u8 = 3;
    pub const UNDEFINED: u8 = 4;
    pub const NULLISH: u8 = 5;
    pub const DIRECT_OBJECT: u8 = 6;
    pub const DIRECT_OBJECT_OR_NULL: u8 = 7;
    pub const DIRECT_OBJECT_OR_UNDEFINED: u8 = 8;
    pub const DIRECT_OBJECT_OR_NULLISH: u8 = 9;
    pub const STRING: u8 = 10;
    pub const BOOLEAN: u8 = 11;
    pub const TAGGED: u8 = 12;
}

/// The atoms a class denotes: each word's exact class is one atom, so a class contains a word's class when its
/// atoms do.
const INT: u8 = 1;
const DOUBLE: u8 = 2;
const NULL: u8 = 4;
const UNDEFINED: u8 = 8;
const OBJECT: u8 = 16;
const STRING: u8 = 32;
const BOOLEAN: u8 = 64;
const ANY: u8 = 0xff;

/// The atoms of each class, indexed by its number. A number past the table is `ANY`.
const ATOMS: [u8; 13] = [
    0,
    INT,
    INT | DOUBLE,
    NULL,
    UNDEFINED,
    NULL | UNDEFINED,
    OBJECT,
    OBJECT | NULL,
    OBJECT | UNDEFINED,
    OBJECT | NULL | UNDEFINED,
    STRING,
    BOOLEAN,
    ANY,
];

/// The class of a slot's values, or of one word. `Sealed`: only this crate's provers mint its proofs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SlotClass(pub u8);

impl SlotClass {
    fn atoms(self) -> u8 {
        ATOMS.get(usize::from(self.0)).copied().unwrap_or(ANY)
    }

    /// Whether every value of `other` is a value of `self` (the lattice's "within"): one mask test.
    #[inline(always)]
    pub fn contains(self, other: SlotClass) -> bool {
        other.atoms() & !self.atoms() == 0
    }

    /// Whether a value of this class may be a heap reference (an object or a string, or the
    /// unknown class). A class without one stores with no barrier log, by type.
    #[inline(always)]
    pub fn may_reference(self) -> bool {
        self.atoms() & (OBJECT | STRING) != 0
    }
}

/// The exact class of `raw`, tested in the runtime's order (`SlotType::of`).
#[inline(always)]
fn exact_class(raw: u64) -> SlotClass {
    let class = if predicate::int32(raw) {
        class::INT32
    } else if is_double(raw) {
        class::NUMBER
    } else if raw == TAG_NULL {
        class::NULL
    } else if raw == TAG_UNDEFINED {
        class::UNDEFINED
    } else if direct_index(raw, Family::Object).is_some() {
        class::DIRECT_OBJECT
    } else if as_bool(raw).is_some() {
        class::BOOLEAN
    } else if direct_index(raw, Family::String).is_some() {
        class::STRING
    } else {
        class::TAGGED
    };
    SlotClass(class)
}

impl Sealed for SlotClass {}

impl Fact for SlotClass {
    type Subject = u64;
}

impl Holds for SlotClass {
    /// The word's class is within this slot class.
    #[inline(always)]
    fn holds(&self, raw: &u64) -> bool {
        self.contains(exact_class(*raw))
    }
}

/// The proof that the word `word` is within the slot class `class`, where it is.
#[inline(always)]
pub fn prove_slot_class(class: SlotClass, word: u64) -> Option<Proven<SlotClass>> {
    check(class, word)
}

/// The exact class of `word`: always holds, so it is the proof a widening join takes.
#[inline(always)]
pub fn class_of(word: u64) -> Proven<SlotClass> {
    proven(exact_class(word), word)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::encoding::ValueLayout;

    #[test]
    fn an_int32_word_is_within_the_number_class_and_not_the_reverse() {
        let word = ValueLayout::INT_TAG;
        let number = SlotClass(class::NUMBER);
        assert!(prove_slot_class(SlotClass(class::INT32), word).is_some());
        assert!(prove_slot_class(number, 0.5f64.to_bits()).is_some());
        assert!(prove_slot_class(SlotClass(class::INT32), 0.5f64.to_bits()).is_none());
        assert!(number.contains(*class_of(word).fact()));
        assert!(!SlotClass(class::INT32).contains(*class_of(0.5f64.to_bits()).fact()));
    }

    #[test]
    fn a_tagged_class_holds_every_word() {
        assert!(prove_slot_class(SlotClass(class::TAGGED), 0.5f64.to_bits()).is_some());
        assert_eq!(*class_of(TAG_NULL).fact(), SlotClass(class::NULL));
    }

    #[test]
    fn the_fact_names_the_exact_class_of_its_word() {
        assert_eq!(*class_of(0.5f64.to_bits()).fact(), SlotClass(class::NUMBER));
    }
}
