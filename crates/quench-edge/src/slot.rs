//! A slot class is both the evidence minted at the store edge and the lattice element
//! recorded by the shape. No class numbers cross that boundary.

use crate::encoding::{TAG_NULL, TAG_UNDEFINED};
use crate::family::{Family, direct_index};
use crate::predicate;
use crate::proof::{Fact, Holds, Proven, check, proven, sealed::Sealed};
use crate::read::{as_bool, is_double};

use crate::Lattice;
use crate::types::{Type, ValueType, language_bit};

const INT: u8 = 1;
const DOUBLE: u8 = 2;
const NULL: u8 = 4;
const UNDEFINED: u8 = 8;
const OBJECT: u8 = 16;
const STRING: u8 = 32;
const BOOLEAN: u8 = 64;
const ANY: u8 = 0xff;

// The declaration order is the byte encoding. Generate enumeration, masks and
// diagnostic names together so adding a variant requires supplying all three.
macro_rules! slot_classes {
    ($($variant:ident => ($mask:expr, $label:literal)),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[repr(u8)]
        pub enum SlotClass { $($variant),+ }

        impl SlotClass {
            pub const ALL: &'static [Self] = &[$(Self::$variant),+];

            pub const fn label(self) -> &'static str {
                match self { $(Self::$variant => $label),+ }
            }
        }

        const ATOMS: [u8; SlotClass::ALL.len()] = [$($mask),+];
    }
}

slot_classes! {
    None => (0, "no_live_object"),
    Int32 => (INT, "int32"),
    Number => (INT | DOUBLE, "number"),
    Null => (NULL, "null"),
    Undefined => (UNDEFINED, "undefined"),
    Nullish => (NULL | UNDEFINED, "nullish"),
    DirectObject => (OBJECT, "direct_object"),
    DirectObjectOrNull => (OBJECT | NULL, "direct_object_or_null"),
    DirectObjectOrUndefined => (OBJECT | UNDEFINED, "direct_object_or_undefined"),
    DirectObjectOrNullish => (OBJECT | NULL | UNDEFINED, "direct_object_or_nullish"),
    String => (STRING, "string"),
    Boolean => (BOOLEAN, "boolean"),
    Tagged => (ANY, "tagged"),
}

impl SlotClass {
    pub fn from_type(ty: Type) -> Self {
        let ty = ty.without_object_shape().machine();
        if ty.is_int32() {
            return Self::Int32;
        }
        match ty.direct_family_nullish() {
            Some(0) => Self::DirectObject,
            Some(bits) => Self::nullable_direct_object(bits),
            None => Self::from_scalar_type(ty),
        }
    }

    fn from_scalar_type(ty: Type) -> Self {
        match ty {
            _ if ty == Type::NEVER => Self::None,
            _ if ty == Type::NUMBER => Self::Number,
            _ if ty == Type::language(ValueType::Null) => Self::Null,
            _ if ty == Type::language(ValueType::Undefined) => Self::Undefined,
            _ if ty == Type::NULLISH => Self::Nullish,
            _ if ty == Type::language(ValueType::String) => Self::String,
            _ if ty == Type::language(ValueType::Boolean) => Self::Boolean,
            _ => Self::Tagged,
        }
    }

    pub fn ty(self) -> Type {
        match self {
            Self::None => Type::NEVER,
            Self::Int32 => Type::INT32,
            Self::Number => Type::NUMBER,
            Self::Null => Type::language(ValueType::Null),
            Self::Undefined => Type::language(ValueType::Undefined),
            Self::Nullish => Type::NULLISH,
            Self::String => Type::language(ValueType::String),
            Self::Boolean => Type::language(ValueType::Boolean),
            Self::Tagged => Type::ANY,
            Self::DirectObject
            | Self::DirectObjectOrNull
            | Self::DirectObjectOrUndefined
            | Self::DirectObjectOrNullish => self.direct_object_ty(),
        }
    }

    /// The type of the direct-object family, widened by the nullish members this class admits.
    fn direct_object_ty(self) -> Type {
        match self {
            Self::DirectObjectOrNull => Type::DIRECT_OBJECT_FAMILY.join(Type::language(ValueType::Null)),
            Self::DirectObjectOrUndefined => {
                Type::DIRECT_OBJECT_FAMILY.join(Type::language(ValueType::Undefined))
            }
            Self::DirectObjectOrNullish => Type::DIRECT_OBJECT_FAMILY.join(Type::NULLISH),
            _ => Type::DIRECT_OBJECT_FAMILY,
        }
    }

    /// The direct-object-or-nullish family named by its nullable bits.
    fn nullable_direct_object(bits: u16) -> Self {
        if bits == language_bit(ValueType::Null) {
            Self::DirectObjectOrNull
        } else if bits == language_bit(ValueType::Undefined) {
            Self::DirectObjectOrUndefined
        } else {
            Self::DirectObjectOrNullish
        }
    }
}

// Invert the same masks that authorize a store. Unrepresentable unions widen to top.
// Every intersection of two classes is representable.
const BY_MASK: [SlotClass; 256] = {
    let mut table = [SlotClass::Tagged; 256];
    let mut i = 0;
    while i < SlotClass::ALL.len() {
        let class = SlotClass::ALL[i];
        assert!(class as usize == i);
        table[ATOMS[i] as usize] = class;
        i += 1;
    }
    let mut i = 0;
    while i < SlotClass::ALL.len() {
        assert!(table[ATOMS[i] as usize] as usize == i);
        i += 1;
    }
    table
};

impl Lattice for SlotClass {
    const TOP: Self = Self::Tagged;
    const BOTTOM: Self = Self::None;

    #[inline]
    fn join(self, other: Self) -> Self {
        BY_MASK[(self.atoms() | other.atoms()) as usize]
    }

    #[inline]
    fn meet(self, other: Self) -> Self {
        BY_MASK[(self.atoms() & other.atoms()) as usize]
    }
}

impl SlotClass {
    fn atoms(self) -> u8 {
        ATOMS[self as usize]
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

/// The exact class of `raw`, tested in the runtime's order (`class_of`).
#[inline(always)]
fn exact_class(raw: u64) -> SlotClass {
    if predicate::int32(raw) {
        SlotClass::Int32
    } else if is_double(raw) {
        SlotClass::Number
    } else if raw == TAG_NULL {
        SlotClass::Null
    } else if raw == TAG_UNDEFINED {
        SlotClass::Undefined
    } else if direct_index(raw, Family::Object).is_some() {
        SlotClass::DirectObject
    } else if as_bool(raw).is_some() {
        SlotClass::Boolean
    } else if direct_index(raw, Family::String).is_some() {
        SlotClass::String
    } else {
        SlotClass::Tagged
    }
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
    fn slot_order_agrees_with_store_admission_and_semantic_widening() {
        for &x in SlotClass::ALL {
            assert_eq!(SlotClass::from_type(x.ty()), x);
            for &y in SlotClass::ALL {
                assert_eq!(x.contains(y), x.join(y) == x);
                assert_eq!(x.contains(y), x.meet(y) == y);
                assert_eq!(x.join(y), SlotClass::from_type(x.ty().join(y.ty())));
                for &z in SlotClass::ALL {
                    assert_eq!(z.contains(x.join(y)), z.contains(x) && z.contains(y));
                    assert_eq!(x.meet(y).contains(z), x.contains(z) && y.contains(z));
                }
            }
        }
    }

    #[test]
    fn an_int32_word_is_within_the_number_class_and_not_the_reverse() {
        let word = ValueLayout::INT_TAG;
        let number = SlotClass::Number;
        assert!(prove_slot_class(SlotClass::Int32, word).is_some());
        assert!(prove_slot_class(number, 0.5f64.to_bits()).is_some());
        assert!(prove_slot_class(SlotClass::Int32, 0.5f64.to_bits()).is_none());
        assert!(number.contains(*class_of(word).fact()));
        assert!(!SlotClass::Int32.contains(*class_of(0.5f64.to_bits()).fact()));
    }

    #[test]
    fn a_tagged_class_holds_every_word() {
        assert!(prove_slot_class(SlotClass::Tagged, 0.5f64.to_bits()).is_some());
        assert_eq!(*class_of(TAG_NULL).fact(), SlotClass::Null);
    }

    #[test]
    fn the_fact_names_the_exact_class_of_its_word() {
        assert_eq!(*class_of(0.5f64.to_bits()).fact(), SlotClass::Number);
    }
}
