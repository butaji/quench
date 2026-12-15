//! What a function throws out of itself, by the representation of the thrown value: the solve's sealed answer
//! (`Proofs::exit_of`, `Proofs::thrown_at`). A throw the image lowers passes the value's word and its kind (`kind`) to
//! the throw edge; a value no kind names is refused by the driver.
use super::abstract_frame::Slot;
use super::abstract_stage::Abstract;
use super::thrown_kind;
use crate::ValueType;
use crate::typed_ir::Type;

/// Whether a value of `ty` may be a Number, which some of the languages `ty` keeps may be (`retain_languages`).
fn may_be_number(ty: Type) -> bool {
    let number = Type::NUMBER.language_bits().unwrap_or(0);
    !ty.retain_languages(number).is_subtype(Type::NEVER)
}

/// The kind of a thrown value: a Number, a string, or an Error record the solve types (every site it may hold is an
/// Error class's), else `Other`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Thrown {
    /// A Number, which the solve types as a Number.
    Number,
    /// A string.
    Text,
    /// A record of an Error class, laid out as `error_class` names.
    ErrorRecord,
    /// Any other value, which no throw edge prints.
    Other,
    /// A Number joined with a word kind: a catch binding it cannot tell the Number's bits from a word. Only a join of
    /// kinds produces it (`join`); no single value has it.
    Mixed,
}

impl Thrown {
    /// The kind the throw edge is passed (`thrown_kind`); `None` for a value no edge prints.
    pub fn kind(self) -> Option<i32> {
        match self {
            Self::Number => Some(thrown_kind::NUMBER),
            Self::Text => Some(thrown_kind::TEXT),
            Self::ErrorRecord => Some(thrown_kind::ERROR_RECORD),
            Self::Other | Self::Mixed => None,
        }
    }

    /// The kind a handler binds for the values of kinds `self` and `other`: a Number with a Number is a Number, the
    /// same kind is itself, a Number with any other kind is `Mixed`, and distinct word kinds are one word.
    pub fn join(self, other: Self) -> Self {
        match (self, other) {
            (a, b) if a == b => a,
            (Self::Mixed, _) | (_, Self::Mixed) => Self::Mixed,
            (Self::Number, _) | (_, Self::Number) => Self::Mixed,
            _ => Self::Other,
        }
    }

    /// The kind of a value a raise leaves to a handler; `None` where the value is `NEVER` and no value reaches it.
    pub(super) fn raised(stage: &Abstract, slot: Slot) -> Option<Self> {
        (slot.ty != Type::NEVER).then(|| Self::of(stage, slot))
    }

    /// The kind of the value `slot` holds. `NEVER` (no path throws it) is `Other`.
    pub(super) fn of(stage: &Abstract, slot: Slot) -> Self {
        if slot.ty == Type::NEVER {
            Self::Other
        } else if slot.ty.is_subtype(Type::NUMBER) {
            Self::Number
        } else if slot.ty.is_subtype(Type::language(ValueType::String)) {
            Self::Text
        } else if stage.only_error_records(slot) {
            Self::ErrorRecord
        } else if may_be_number(slot.ty) {
            Self::Mixed
        } else {
            Self::Other
        }
    }
}
