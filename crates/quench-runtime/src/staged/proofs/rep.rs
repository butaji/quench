//! The representation a solved slot takes, decided on the solver's side. The lowering names each class by a total
//! match (`closed::Rep`, which is `ClosedRep`), and asks the solve for it only through `Proofs`, so the decision sits
//! with the facts it reads. `ClosedRep` is the closed world's extension of the open depths' `Rep`: the words only an
//! AOT build holds. `ClosedRep::open` projects it onto `Rep` where the open depths hold the same word.
use quench_edge::Lattice;

use crate::staged::abstract_frame::{Slot, text_word};
use crate::staged::abstract_program::closure;
use crate::staged::abstract_stage::Abstract;
use crate::staged::closed_numbers::NumberHeld;
use crate::staged::numeric::ArithmeticMode;
use crate::staged::program_set::ProgramSet;
use crate::bytecode::{ImmediateRole, WideInstruction};
use crate::typed_ir::{Rep, Type};
use crate::vm::operations::BINARY_OP_FLOOR_REMAINDER;
use crate::ValueType;

/// How a value is held in a closed build: the open `Rep` plus the words only a closed world has (an int32 or absent,
/// a binary64 or absent, a word of an object or string, a byte, a boolean or absent, and a value the build holds whole).
/// It has no `Int64`; its `Tagged` is the one the closed lowering produces only for a Number whose integer subtype its
/// facts leave open (`tagged_number`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ClosedRep {
    /// An int32 word, as `Rep::Int32`.
    Int32,
    /// A binary64 word, as `Rep::Float64`.
    Float64,
    /// A Number whose integer subtype is open, as the `Value` word `Rep::Tagged` holds: an int32 boxed as an int, a
    /// binary64 as its own bits (`box_float`). It holds Numbers only, and no absent value.
    Tagged,
    /// An int32 or `undefined` or `null`, as the int32-or-absent word of `ValueLayout`.
    Optional,
    /// A Number or `undefined` or `null`, as the binary64 word, with `ValueLayout`'s absent constants.
    MaybeNumber,
    /// `null` or `undefined` among objects and strings, as their words; a reference's address is the closed world's.
    Word,
    /// A boolean, as 0 or 1.
    Byte,
    /// A boolean or `undefined` or `null`, as a word: a boolean as its runtime bits, an absent value as `ValueLayout`'s
    /// absent word (`Word`'s constants), which no boolean's bits are.
    MaybeByte,
    /// A value the build holds whole: it has no word of its own and is never written.
    Static,
}

impl ClosedRep {
    /// The representation a host-edge wire value holds in a closed home.
    pub const fn from_wire(wire: quench_facts::host_edges::Wire) -> Self {
        use quench_facts::host_edges::Wire;
        match wire {
            Wire::I8 => Self::Byte,
            Wire::I32 => Self::Int32,
            Wire::I64 => Self::Word,
            Wire::F64 => Self::Float64,
        }
    }

    /// The open representation this one is, where the open depths hold the same word: `Int32` and `Float64`. The
    /// closed-only words have none.
    pub fn open(self) -> Option<Rep> {
        match self {
            Self::Int32 => Some(Rep::Int32),
            Self::Float64 => Some(Rep::Float64),
            Self::Tagged => Some(Rep::Tagged),
            Self::Optional | Self::MaybeNumber | Self::Word | Self::Byte | Self::MaybeByte | Self::Static => None,
        }
    }

    /// The one join of two closed representations: the representation that holds the values of both, or a refusal
    /// where no one representation does. `Static` is the identity; an int32 and a binary64 give `Float64`; an int32
    /// and an `Optional` give `Optional`; a Number and an absent value give `MaybeNumber`; a boolean and a boolean or
    /// absent value give `MaybeByte`. No conversion is invented.
    pub fn join(a: Self, b: Self) -> Result<Self, RepRefusal> {
        use ClosedRep::{Byte, Float64, Int32, MaybeByte, MaybeNumber, Optional, Static, Tagged};
        Ok(match (a, b) {
            (a, b) if a == b => a,
            (Static, other) | (other, Static) => other,
            (Tagged, Int32 | Float64) | (Int32 | Float64, Tagged) => Tagged,
            (Int32, Float64) | (Float64, Int32) => Float64,
            (Int32, Optional) | (Optional, Int32) => Optional,
            (Int32 | Float64 | Optional | MaybeNumber, Int32 | Float64 | Optional | MaybeNumber) => MaybeNumber,
            (Byte | MaybeByte, Byte | MaybeByte) => MaybeByte,
            _ => return Err(RepRefusal::Join(a, b)),
        })
    }
}

/// Why a reachable slot names no single representation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RepRefusal {
    /// A static reference joined with another value, which no one word holds.
    StaticJoin,
    /// A type no one word holds.
    NoWord(Type),
    /// Two representations that no one representation holds together.
    Join(ClosedRep, ClosedRep),
}

impl std::fmt::Display for RepRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::StaticJoin => f.write_str("a static reference joined with another value"),
            Self::NoWord(ty) => write!(f, "a value of type {ty:?} no one word holds"),
            Self::Join(a, b) => write!(f, "a register holds both {a:?} and {b:?}"),
        }
    }
}

/// The representation a slot takes: `Ok(None)` for a slot no path reaches.
pub type RepResult = Result<Option<ClosedRep>, RepRefusal>;

/// The class of the value a register holds, by the solve's proof of its slot: an int32 first among the Number homes,
/// then a binary64, a byte, a Number-or-undefined, a boolean-or-undefined, or a word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeldClass {
    Int32,
    Float64,
    Byte,
    Optional,
    MaybeByte,
    Word,
    /// A Number whose integer subtype is open, held as its tagged word (`ClosedRep::Tagged`).
    Tagged,
}

impl From<NumberHeld> for ClosedRep {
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
        return Ok(Some(ClosedRep::Static));
    }
    if tagged_number(stage, slot) {
        return Ok(Some(ClosedRep::Tagged));
    }
    if let Some(rep) = scalar(slot) {
        return Ok(Some(rep));
    }
    let objects = Type::language(ValueType::Object).join(Type::NULLISH);
    if slot.ty.is_subtype(objects) && !stage.sites(slot.value).is_empty() {
        if stage.may_lack_address(slot) && !stage.prototype_object(slot) {
            return Err(RepRefusal::StaticJoin);
        }
        return Ok(Some(ClosedRep::Word));
    }
    if text_word(slot.ty) {
        return Ok(Some(ClosedRep::Word));
    }
    Err(RepRefusal::NoWord(slot.ty))
}

/// Whether `slot` is a Number whose integer subtype its facts leave open, so its word is `ClosedRep::Tagged`. The rule:
/// the program is Lua-exact (`Abstract::exact_numbers`: some row is an `ArithmeticMode::Exact` operation, whose result
/// is an int32 or a float by the operands' subtypes), and the slot is a Number that is no int32 (`INT32`) and no
/// value the build holds whole (a constant, or a held value). An int32-proven slot keeps its int32 home, and a
/// JavaScript program (no Exact row) keeps every Number a binary64 as before.
pub fn tagged_number(stage: &Abstract, slot: Slot) -> bool {
    stage.exact_numbers()
        && slot.ty != Type::NEVER
        && slot.ty.is_subtype(Type::NUMBER)
        && !slot.ty.is_subtype(Type::INT32)
        && slot.value.word.as_constant().is_none()
        && !held(stage, slot)
        && !stage.prototype_held(slot, static_field)
}

/// Whether the program `set` has a Lua-exact Number row (`ArithmeticMode::Exact`, or the floored remainder): the
/// program whose Numbers keep their integer subtype (`tagged_number`).
pub fn uses_exact_numbers(set: &ProgramSet<'_>) -> bool {
    (0..set.function_count()).any(|global| {
        set.instructions(global as u32).iter().any(|&instruction| exact_row(instruction))
    })
}

/// Whether `instruction` is a Binary operator row whose Number operation is exact.
fn exact_row(instruction: WideInstruction) -> bool {
    instruction.op().immediate_role() == ImmediateRole::BinaryOperator
        && (instruction.binary_operator() == BINARY_OP_FLOOR_REMAINDER
            || ArithmeticMode::from_operator(instruction.binary_operator()).is_some_and(|(_, mode)| mode == ArithmeticMode::Exact))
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
    } else if is_maybe_byte(slot.ty) {
        HeldClass::MaybeByte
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
    slot == Slot::UNSET || held(stage, slot) || scalar(slot) == Some(ClosedRep::Static)
}

/// The representation two definitions of one home share: the join of their proofs (`ClosedRep::join`). `Err` names two
/// that no one representation holds. A value the build holds whole is never written (`Homes::write` skips it), so a
/// register that also holds words elsewhere keeps their home.
pub fn join_reps(a: Option<ClosedRep>, b: Option<ClosedRep>) -> Result<Option<ClosedRep>, String> {
    match (a, b) {
        (None, other) | (other, None) => Ok(other),
        (Some(a), Some(b)) => ClosedRep::join(a, b).map(Some).map_err(|refusal| refusal.to_string()),
    }
}

fn scalar(slot: Slot) -> Option<ClosedRep> {
    if let Some(held) = slot.number_held() {
        return Some(held.into());
    }
    if slot.ty.is_subtype(Type::language(ValueType::Boolean)) {
        return Some(ClosedRep::Byte);
    }
    if is_maybe_byte(slot.ty) {
        return Some(ClosedRep::MaybeByte);
    }
    if slot.value.word.as_constant().is_some() || slot.ty.body_index().is_some() {
        return Some(ClosedRep::Static);
    }
    None
}

/// Whether `ty` is a boolean or absent value that holds a boolean: its languages are Boolean with `null` or `undefined`
/// (and no other), so no word holds a record. A pure absent type (`Type::NULLISH`) is no such value.
fn is_maybe_byte(ty: Type) -> bool {
    let booleans = Type::language(ValueType::Boolean).join(Type::NULLISH);
    ty != Type::NEVER && ty.is_subtype(booleans) && !ty.is_subtype(Type::NULLISH)
}
