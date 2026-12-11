//! A register's slot made from what an edge proved of it: an int32 range, the binary64 Numbers it
//! may be, or only its type. These are how a tier that keeps its own facts per register hands them
//! to the product stage (`guided::GuidedFrame`), so its rows read them as the solve's.

use super::super::abstract_stage::{AbstractValue, int_word};
use super::Slot;
use crate::typed_ir::{IntRange, Reals, Type};

impl Slot {
    /// An int32 register in `range`: its word is the int32's bits.
    pub fn of_ints(range: IntRange) -> Self {
        Self {
            value: AbstractValue::plain(int_word(range)),
            ty: Type::int(range),
        }
    }

    /// A binary64 register whose value is one of `reals`.
    pub fn of_reals(reals: Reals) -> Self {
        Self {
            value: AbstractValue::number(reals),
            ty: Type::NUMBER,
        }
    }

    /// A register of type `ty`, with no finer word.
    pub const fn of_type(ty: Type) -> Self {
        Self {
            value: AbstractValue::TOP,
            ty,
        }
    }
}
