//! Rep decisions shared by registers, fields and captured cells. The solver decides a slot's representation
//! (`quench_runtime::staged::proofs::rep_of_slot`); this module names the closed layer's word for each decision.
use super::{Builder, Rep, closed_code as code, ir, tagged};
use crate::compiled::base_region::throws::Bound;
use quench_facts::thrown::Thrown;
use quench_runtime::typed_ir::Lattice;
use quench_runtime::staged::value;
use quench_runtime::ValueType;
use quench_runtime::typed_ir::Type;

/// A dynamic Number or `undefined`: an int32-or-absent word where its Number side is proved an int32
/// (`Rep::Optional`), else a Number-or-undefined binary64 (`Rep::MaybeNumber`).
pub fn optional() -> Type {
    Type::NUMBER.join(Type::language(ValueType::Undefined))
}

pub use quench_runtime::staged::abstract_program::closure;

/// `value` of representation `rep` as a home of representation `home` keeps it: an int32 widened, a binary64
/// narrowed, either as the int32-or-`undefined` word, that word as a Number, `undefined`'s or `null`'s word as its
/// absent int32; any of them as the Number-or-undefined binary64, which a binary64 is unchanged (a binary64 value is
/// never `ValueLayout::UNDEFINED_NUMBER`: every read of a Number-or-undefined as a Number turns it into NaN), and
/// that binary64 as its Number. A narrowed value is read only where the solve proves it an int32, so the truncation
/// is exact. A byte as the boolean-or-absent word is its boolean (`boolean_of_byte`). `Err` names a home a value of
/// another class reaches.
pub fn convert(builder: &mut Builder<'_>, value: ir::Value, rep: Rep, home: Rep) -> Result<ir::Value, Rep> {
    let converted = match home {
        _ if rep == home => Some(value),
        Rep::Int32 => to_int32(builder, value, rep),
        Rep::Float64 => to_float64(builder, value, rep),
        Rep::Optional => to_optional(builder, value, rep),
        Rep::MaybeNumber => to_maybe_number(builder, value, rep),
        Rep::MaybeByte => to_maybe_byte(builder, value, rep),
        Rep::Tagged => to_tagged(builder, value, rep),
        // A word converts from no other word; a boolean-or-absent word converts to no byte (its absent words are no
        // booleans, and a boolean is a byte only where the facts prove it present: not a conversion).
        Rep::Word | Rep::Byte | Rep::Static => None,
    };
    converted.ok_or(home)
}

/// The boolean word of the byte `value` (a `Rep::Byte` word, an I8 or a zero-extended I64): its runtime bits, `FALSE`
/// or `TRUE`, which `MaybeByte` holds. The one rule the byte-to-boolean-or-absent conversion and an element read of a
/// byte place with an absent hole share.
pub(super) fn boolean_of_byte(builder: &mut Builder<'_>, value: ir::Value) -> ir::Value {
    code::boolean_word(builder, value, quench_runtime::staged::proofs::ClosedRep::false_word() as i64)
}

/// `value` of representation `rep` as the boolean-or-absent word: a byte's boolean (`boolean_of_byte`).
fn to_maybe_byte(builder: &mut Builder<'_>, value: ir::Value, rep: Rep) -> Option<ir::Value> {
    (rep == Rep::Byte).then(|| boolean_of_byte(builder, value))
}

/// `value` of representation `rep` as an int32: narrowed, a Number's int32 part read where it is one.
fn to_int32(builder: &mut Builder<'_>, value: ir::Value, rep: Rep) -> Option<ir::Value> {
    Some(match rep {
        Rep::Float64 => code::narrow(builder, value),
        Rep::Optional => {
            let number = code::optional_number(builder, value);
            code::narrow(builder, number)
        }
        Rep::MaybeNumber => {
            let number = code::maybe_number(builder, value);
            code::narrow(builder, number)
        }
        _ => return None,
    })
}

/// `value` of representation `rep` as a tagged Number: an int32 boxed as an int, a binary64 boxed as a float
/// (`tagged::box_float`, which keeps its subtype). An absent value is no tagged Number, so `None`.
fn to_tagged(builder: &mut Builder<'_>, value: ir::Value, rep: Rep) -> Option<ir::Value> {
    Some(match rep {
        Rep::Int32 => tagged::box_int(builder, value),
        Rep::Float64 => tagged::box_float(builder, value),
        Rep::Optional | Rep::MaybeNumber | Rep::Word | Rep::Byte | Rep::MaybeByte | Rep::Static | Rep::Tagged => return None,
    })
}

/// `value` of representation `rep` as a binary64: an int32 widened, a Number read out of its optional, maybe or
/// tagged form.
fn to_float64(builder: &mut Builder<'_>, value: ir::Value, rep: Rep) -> Option<ir::Value> {
    Some(match rep {
        Rep::Int32 => code::widen(builder, value),
        Rep::Optional => code::optional_number(builder, value),
        Rep::MaybeNumber => code::maybe_number(builder, value),
        Rep::Tagged => tagged::unbox_float(builder, value),
        _ => return None,
    })
}

/// `value` of representation `rep` as an optional word: an int32, a binary64 or an absent value boxed as one.
fn to_optional(builder: &mut Builder<'_>, value: ir::Value, rep: Rep) -> Option<ir::Value> {
    Some(match rep {
        Rep::Int32 => code::optional_of_int32(builder, value),
        // A Number side the solve proves an int32 holds no NaN, so every NaN is an absent value.
        Rep::Float64 | Rep::MaybeNumber => code::optional_of_number(builder, value),
        Rep::Word => code::optional_of_absent(builder, value),
        _ => return None,
    })
}

/// `value` of representation `rep` as a Number-or-undefined binary64.
fn to_maybe_number(builder: &mut Builder<'_>, value: ir::Value, rep: Rep) -> Option<ir::Value> {
    Some(match rep {
        Rep::Int32 => code::widen(builder, value),
        Rep::Float64 => value,
        Rep::Optional => code::maybe_of_optional(builder, value),
        Rep::Word => code::maybe_of_absent(builder, value),
        Rep::Tagged => tagged::unbox_float(builder, value),
        _ => return None,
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
