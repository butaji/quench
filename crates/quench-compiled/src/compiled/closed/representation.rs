//! Representation decisions shared by registers, fields and captured cells. The solver decides a slot's representation
//! (`quench_runtime::staged::proofs::rep_of_slot`); this module names the closed layer's word for each decision.
use super::{Builder, Rep, closed_code as code, ir};
use quench_runtime::staged::closed_numbers::NumberHeld;
use quench_runtime::staged::proofs::{RepProof, join_reps};
use quench_runtime::ValueType;
use quench_runtime::typed_ir::Type;

/// A dynamic Number or `undefined`: an int32-or-absent word where its Number side is proved an int32
/// (`Rep::Optional`), else a Number-or-undefined binary64 (`Rep::MaybeNumber`).
pub fn optional() -> Type {
    Type::NUMBER.join(Type::language(ValueType::Undefined))
}

pub use quench_runtime::staged::abstract_program::closure;

/// The representation a home keeps for two definitions: the solver's join (`join_reps`), named in the closed layer's words.
pub fn join(a: Option<Rep>, b: Option<Rep>) -> Result<Option<Rep>, String> {
    join_reps(a.map(RepProof::from), b.map(RepProof::from)).map(|joined| joined.map(Rep::from))
}

impl From<Rep> for RepProof {
    fn from(rep: Rep) -> Self {
        match rep {
            Rep::Int32 => Self::Int32,
            Rep::Float64 => Self::Float64,
            Rep::Optional => Self::Optional,
            Rep::MaybeNumber => Self::MaybeNumber,
            Rep::Word => Self::Word,
            Rep::Byte => Self::Byte,
            Rep::Static => Self::Static,
        }
    }
}

impl From<RepProof> for Rep {
    fn from(proof: RepProof) -> Self {
        match proof {
            RepProof::Int32 => Self::Int32,
            RepProof::Float64 => Self::Float64,
            RepProof::Optional => Self::Optional,
            RepProof::MaybeNumber => Self::MaybeNumber,
            RepProof::Word => Self::Word,
            RepProof::Byte => Self::Byte,
            RepProof::Static => Self::Static,
        }
    }
}

impl From<NumberHeld> for Rep {
    fn from(held: NumberHeld) -> Self {
        match held {
            NumberHeld::Int32 => Self::Int32,
            NumberHeld::Float64 => Self::Float64,
            NumberHeld::Optional => Self::Optional,
            NumberHeld::MaybeNumber => Self::MaybeNumber,
        }
    }
}

/// `value` of representation `rep` as a home of representation `home` keeps it: an int32 widened, a binary64
/// narrowed, either as the int32-or-`undefined` word, that word as a Number, `undefined`'s or `null`'s word as its
/// absent int32; any of them as the Number-or-undefined binary64, which a binary64 is unchanged (a binary64 value is
/// never `ValueLayout::UNDEFINED_NUMBER`: every read of a Number-or-undefined as a Number turns it into NaN), and
/// that binary64 as its Number. A narrowed value is read only where the solve proves it an int32, so the truncation
/// is exact. `Err` names a home a value of another class reaches.
pub fn convert(builder: &mut Builder<'_>, value: ir::Value, rep: Rep, home: Rep) -> Result<ir::Value, Rep> {
    Ok(match (rep, home) {
        (rep, home) if rep == home => value,
        (Rep::Int32, Rep::Float64) => code::widen(builder, value),
        (Rep::Float64, Rep::Int32) => code::narrow(builder, value),
        (Rep::Int32, Rep::Optional) => code::optional_of_int32(builder, value),
        (Rep::Float64, Rep::Optional) => code::optional_of_number(builder, value),
        (Rep::Optional, Rep::Float64) => code::optional_number(builder, value),
        (Rep::Optional, Rep::Int32) => {
            let number = code::optional_number(builder, value);
            code::narrow(builder, number)
        }
        (Rep::Word, Rep::Optional) => code::optional_of_absent(builder, value),
        (Rep::Int32, Rep::MaybeNumber) => code::widen(builder, value),
        (Rep::Float64, Rep::MaybeNumber) => value,
        (Rep::Optional, Rep::MaybeNumber) => code::maybe_of_optional(builder, value),
        (Rep::Word, Rep::MaybeNumber) => code::maybe_of_absent(builder, value),
        // A Number side the solve proves an int32 holds no NaN, so every NaN is an absent value.
        (Rep::MaybeNumber, Rep::Optional) => code::optional_of_number(builder, value),
        (Rep::MaybeNumber, Rep::Float64) => code::maybe_number(builder, value),
        (Rep::MaybeNumber, Rep::Int32) => {
            let number = code::maybe_number(builder, value);
            code::narrow(builder, number)
        }
        (_, home) => return Err(home),
    })
}
