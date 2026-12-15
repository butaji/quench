//! What a function throws out of itself, by the representation of the thrown value: the solve's sealed answer
//! (`Proofs::exit_of`, `Proofs::thrown_at`). A throw the image lowers passes the value's word and its kind (`kind`) to
//! the throw edge; a value no kind names is refused by the driver.
use super::abstract_frame::Slot;
use super::thrown_kind;
use crate::ValueType;
use crate::typed_ir::Type;

/// The kind of a thrown value: a Number or a string the solve types, else `Other`. The solve types no error record,
/// since no construction of an Error is a site of its own, so a thrown object is `Other`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Thrown {
    /// A Number, which the solve types as a Number.
    Number,
    /// A string.
    Text,
    /// Any other value, which no throw edge prints.
    Other,
}

impl Thrown {
    /// The kind the throw edge is passed (`thrown_kind`); `None` for a value no edge prints.
    pub fn kind(self) -> Option<i32> {
        match self {
            Self::Number => Some(thrown_kind::NUMBER),
            Self::Text => Some(thrown_kind::TEXT),
            Self::Other => None,
        }
    }

    /// The kind of the value `slot` holds. `NEVER` (no path throws it) is `Other`.
    pub(super) fn of(slot: Slot) -> Self {
        if slot.ty == Type::NEVER {
            Self::Other
        } else if slot.ty.is_subtype(Type::NUMBER) {
            Self::Number
        } else if slot.ty.is_subtype(Type::language(ValueType::String)) {
            Self::Text
        } else {
            Self::Other
        }
    }
}
