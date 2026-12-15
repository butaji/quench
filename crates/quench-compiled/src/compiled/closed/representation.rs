//! Rep decisions shared by registers, fields and captured cells. The solver decides a slot's representation
//! (`quench_runtime::staged::proofs::rep_of_slot`); this module names the closed layer's word for each decision.
use super::{Builder, Rep, closed_code as code, ir};
use crate::compiled::base_region::throws::Bound;
use quench_facts::thrown::Thrown;
use quench_runtime::typed_ir::Lattice;
use quench_runtime::staged::proofs::join_reps;
use quench_runtime::staged::value;
use quench_runtime::ValueType;
use quench_runtime::typed_ir::Type;

/// A dynamic Number or `undefined`: an int32-or-absent word where its Number side is proved an int32
/// (`Rep::Optional`), else a Number-or-undefined binary64 (`Rep::MaybeNumber`).
pub fn optional() -> Type {
    Type::NUMBER.join(Type::language(ValueType::Undefined))
}

pub use quench_runtime::staged::abstract_program::closure;

/// The representation a home keeps for two definitions: the solver's join (`join_reps`).
pub fn join(a: Option<Rep>, b: Option<Rep>) -> Result<Option<Rep>, String> {
    join_reps(a, b)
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

/// The value and representation a handler's register takes for the thrown `word` of kind `kind`, as `bound` names it:
/// the word as it is, the Number's binary64 (`number_from_bits`), or the mixed word (`mixed_word`). The caller writes it
/// through the register's home (`homes::define`), which converts the binary64 to an int32 home where that is the home.
/// `None` for a binding no representation takes.
pub fn payload(builder: &mut Builder<'_>, word: ir::Value, kind: ir::Value, bound: Bound) -> Option<(ir::Value, Rep)> {
    match bound {
        Bound::Rep(Rep::Word) => Some((word, Rep::Word)),
        Bound::Rep(Rep::Int32 | Rep::Float64) => Some((code::number_from_bits(builder, word), Rep::Float64)),
        Bound::Mixed => Some((mixed_word(builder, word, kind)?, Rep::Word)),
        Bound::Rep(_) => None,
    }
}

/// The word of a thrown value whose kinds mix a Number with another kind: where the payload's kind is the Number's, the
/// Number's bits boxed as a word home holds them (`value::number_word`); else the word as it is. The two arms join on it.
fn mixed_word(builder: &mut Builder<'_>, word: ir::Value, kind: ir::Value) -> Option<ir::Value> {
    let number_kind = Thrown::Number.kind()?;
    let number = builder.create_block();
    let other = builder.create_block();
    let join = builder.create_block();
    let result = builder.append_block_param(join, ir::types::I64);
    let is_number = code::word_is(builder, kind, i64::from(number_kind));
    code::branch(builder, is_number, number, other);
    builder.switch_to_block(number);
    let binary64 = code::number_from_bits(builder, word);
    let boxed = value::number_word(code::scalar_machine(builder), binary64);
    code::jump(builder, join, &[boxed]);
    builder.switch_to_block(other);
    code::jump(builder, join, &[word]);
    builder.switch_to_block(join);
    Some(result)
}
