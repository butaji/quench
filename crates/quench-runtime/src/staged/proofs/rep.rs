//! The representation a solved slot takes, decided on the solver's side. The lowering names each class by a total
//! match (`closed::Rep`), and asks the solve for it only through `Proofs`, so the decision sits with the facts it reads.
use quench_edge::Lattice;
use crate::staged::abstract_frame::{Slot, text_word};
use crate::staged::abstract_program::closure;
use crate::staged::abstract_stage::Abstract;
use crate::staged::closed_numbers::NumberHeld;
use crate::typed_ir::Type;
use crate::ValueType;
use std::fmt;

/// The representation a slot's value takes, as the solver proves it: an int32, a binary64, a Number-or-undefined in
/// either of its two forms, a byte, a word, or a value the build holds whole (`Static`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RepProof {
    Int32,
    Float64,
    Optional,
    MaybeNumber,
    Word,
    Byte,
    Static,
}

/// Why a reachable slot names no single representation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RepRefusal {
    /// A static reference joined with another value, which no one word holds.
    StaticJoin,
    /// A type no one word holds.
    NoWord(Type),
}

/// The representation a slot takes: `Ok(None)` for a slot no path reaches.
pub type RepResult = Result<Option<RepProof>, RepRefusal>;

/// The class of the value a register holds, by the solve's proof of its slot: an int32 first among the Number homes,
/// then a binary64, a byte, a Number-or-undefined, or a word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeldClass {
    Int32,
    Float64,
    Byte,
    Optional,
    Word,
}

impl fmt::Display for RepRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::StaticJoin => f.write_str("a static reference joined with another value"),
            Self::NoWord(ty) => write!(f, "a value of type {ty:?} no one word holds"),
        }
    }
}

impl From<NumberHeld> for RepProof {
    fn from(held: NumberHeld) -> Self {
        match held {
            NumberHeld::Int32 => Self::Int32,
            NumberHeld::Float64 => Self::Float64,
            NumberHeld::Optional => Self::Optional,
            NumberHeld::MaybeNumber => Self::MaybeNumber,
        }
    }
}

/// The representation `slot` takes. An unreached slot (`Slot::UNSET`) contributes nothing; a reachable value needs a
/// proof or a machine home.
pub fn rep_of_slot(stage: &Abstract, slot: Slot) -> RepResult {
    if slot == Slot::UNSET {
        return Ok(None);
    }
    if held(stage, slot) || stage.prototype_held(slot, static_field) {
        return Ok(Some(RepProof::Static));
    }
    if let Some(rep) = scalar(slot) {
        return Ok(Some(rep));
    }
    let objects = Type::language(ValueType::Object).join(Type::NULLISH);
    if slot.ty.is_subtype(objects) && !stage.sites(slot.value).is_empty() {
        if stage.may_lack_address(slot) && !stage.prototype_object(slot) {
            return Err(RepRefusal::StaticJoin);
        }
        return Ok(Some(RepProof::Word));
    }
    if text_word(slot.ty) {
        return Ok(Some(RepProof::Word));
    }
    Err(RepRefusal::NoWord(slot.ty))
}

/// The class of `slot`'s value, as a register holding it keeps it.
pub(super) fn held_class_of(slot: Slot) -> HeldClass {
    let number = slot.ty != Type::NEVER && slot.ty.is_subtype(Type::NUMBER);
    if slot.number_held() == Some(NumberHeld::Int32) {
        HeldClass::Int32
    } else if number {
        HeldClass::Float64
    } else if slot.ty == Type::language(ValueType::Boolean) {
        HeldClass::Byte
    } else if slot.ty == Type::NUMBER.join(Type::language(ValueType::Undefined)) {
        HeldClass::Optional
    } else {
        HeldClass::Word
    }
}

fn held(stage: &Abstract, slot: Slot) -> bool {
    closure(stage, slot).is_some()
        || stage.host_value(slot).is_some()
        || stage.realm_held(slot)
        || stage.virtual_view(slot)
}

/// Leaves of the prototype proof. The runtime visits prototype edges itself.
fn static_field(stage: &Abstract, slot: Slot) -> bool {
    slot == Slot::UNSET || held(stage, slot) || scalar(slot) == Some(RepProof::Static)
}

/// The representation two definitions of one home share: the join of their proofs. `Err` names two that no one
/// representation holds. A value the build holds whole is never written (`Homes::write` skips it), so a register that
/// also holds words elsewhere keeps their home.
pub fn join_reps(a: Option<RepProof>, b: Option<RepProof>) -> Result<Option<RepProof>, String> {
    Ok(match (a, b) {
        (None, other) | (other, None) => other,
        (Some(a), Some(b)) if a == b => Some(a),
        (Some(RepProof::Static), other) | (other, Some(RepProof::Static)) => other,
        (Some(RepProof::Int32 | RepProof::Optional), Some(RepProof::Int32 | RepProof::Optional)) => Some(RepProof::Optional),
        (Some(RepProof::Int32 | RepProof::Float64), Some(RepProof::Int32 | RepProof::Float64)) => Some(RepProof::Float64),
        (
            Some(RepProof::Int32 | RepProof::Float64 | RepProof::Optional | RepProof::MaybeNumber),
            Some(RepProof::Int32 | RepProof::Float64 | RepProof::Optional | RepProof::MaybeNumber),
        ) => Some(RepProof::MaybeNumber),
        (Some(a), Some(b)) => return Err(format!("a register holds both {a:?} and {b:?}")),
    })
}

fn scalar(slot: Slot) -> Option<RepProof> {
    if let Some(held) = slot.number_held() {
        return Some(held.into());
    }
    if slot.ty.is_subtype(Type::language(ValueType::Boolean)) {
        return Some(RepProof::Byte);
    }
    if slot.value.word.as_constant().is_some() || slot.ty.body_index().is_some() {
        return Some(RepProof::Static);
    }
    None
}
