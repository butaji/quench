//! The value-type vocabulary: the semantic `Type` lattice, its integer ranges and the machine `Rep`s, as pure
//! data and order with no heap or VM behind them. The runtime's `typed_ir` re-exports them, and the b-jit stencils mount
//! this file by `#[path]`, so both tiers fold the same facts. Each child is mounted by an explicit `#[path]`, so the mount
//! resolves the same files in every crate that includes this one.

#[path = "types/int_range.rs"]
mod int_range;
#[path = "types/int_type.rs"]
mod int_type;
#[path = "types/representation.rs"]
mod representation;
#[path = "types/semantic.rs"]
mod semantic;

pub use int_range::IntRange;
pub use representation::Rep;
pub use semantic::{ANY_LANGUAGES, Languages, Type, TypeKind, language_bit};

/// The evidence a raw write needs to preserve the observed slot type.
/// A declined write goes through the VM, which may widen the observation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoreAdmission {
    Proven,
    Int32,
    DirectObject,
}

impl StoreAdmission {
    /// The test remaining after specialization. A direct-object guard includes
    /// exactly the nullish alternatives the slot already admits.
    #[inline]
    pub const fn check(self, slot: Type) -> Option<Type> {
        match self {
            Self::Proven => None,
            Self::Int32 => Some(Type::INT32),
            Self::DirectObject => Some(slot),
        }
    }

    #[inline(always)]
    pub fn of(slot: Type, value: Type) -> Option<Self> {
        if value.is_subtype(slot) {
            return Some(Self::Proven);
        }
        if slot.direct_object_part() == Some(Type::DIRECT_OBJECT_FAMILY) {
            return Some(Self::DirectObject);
        }
        Type::INT32.is_subtype(slot).then_some(Self::Int32)
    }
}

/// An ECMAScript language type; `Function` marks callable objects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValueType {
    Undefined,
    Null,
    Boolean,
    Number,
    String,
    Symbol,
    BigInt,
    Object,
    Function,
}

impl ValueType {
    /// Whether the type is `undefined` or `null`.
    #[inline]
    pub fn is_nullish(self) -> bool {
        matches!(self, ValueType::Undefined | ValueType::Null)
    }
}

/// The shift that keeps a 32-bit shift count within its width: a count reads its low five bits.
pub const WORD32_SHIFT_MASK: u32 = u32::BITS - 1;

#[cfg(test)]
mod store_tests {
    use super::*;
    use crate::id::ShapeId;

    #[test]
    fn every_direct_store_preserves_the_slot_observation() {
        let facts = [
            Type::NEVER,
            Type::ANY,
            Type::UNDEFINED,
            Type::NULLISH,
            Type::INT32,
            Type::NUMBER,
            Type::IMMEDIATE,
            Type::DIRECT_OBJECT_FAMILY,
            Type::NULLABLE_DIRECT_OBJECT,
            Type::direct_object(ShapeId::from_raw(7)),
            Type::function_body(1),
            Type::function_identity(2),
        ];
        for slot in (0..=u16::MAX).map(Type::languages).chain(facts) {
            for value in facts {
                let admission = StoreAdmission::of(slot, value);
                assert_eq!(admission == Some(StoreAdmission::Proven), value.is_subtype(slot));
                match admission {
                    Some(test @ (StoreAdmission::DirectObject | StoreAdmission::Int32)) => {
                        let guard = test.check(slot).unwrap();
                        assert!(guard.is_subtype(slot));
                        assert!(guard == Type::INT32 || guard.direct_object_part() == Some(Type::DIRECT_OBJECT_FAMILY));
                    }
                    None => assert!(!Type::INT32.is_subtype(slot)),
                    Some(StoreAdmission::Proven) => {}
                }
            }
        }
    }
}
