//! The representations of a Number-or-absent value, as Cranelift builder entries of the staged rules in
//! `quench_runtime::staged::closed_numbers`.
use super::*;
use crate::compiled::emit_machine::of_in_lane;
use quench_emit::Builder;
use quench_runtime::staged::closed_numbers as staged;

/// The integer constant `bits` of type `ty` (an int32, a word, a byte).
pub fn constant(builder: &mut Builder<'_>, ty: ir::Type, bits: i64) -> ir::Value {
    staged::constant(builder, of_in_lane(ty), bits)
}

/// The binary64 constant `value`.
pub fn number(builder: &mut Builder<'_>, value: f64) -> ir::Value {
    staged::number(builder, value)
}

/// An int32 widened to the binary64 that holds it exactly (the join of an int32 fact and a Number one).
pub fn widen(builder: &mut Builder<'_>, int32: ir::Value) -> ir::Value {
    staged::widen(builder, int32)
}

/// A binary64 a fact proves an int32 (a relation held of an int32 or `undefined`, which NaN fails) as that int32.
pub fn narrow(builder: &mut Builder<'_>, number: ir::Value) -> ir::Value {
    staged::narrow(builder, number)
}

/// The word of an absent value (`staged::closed_numbers::absent_word`).
/// Whether the word `word` is the constant `bits`, as a condition's byte (an edge test's compare of a word home).
pub fn word_is(builder: &mut Builder<'_>, word: ir::Value, bits: i64) -> ir::Value {
    staged::word_is(builder, word, bits)
}

pub fn absent(builder: &mut Builder<'_>, absent: staged::Absent) -> ir::Value {
    staged::absent_word(builder, absent)
}

/// `builder` as the scalar machine the staged rows are written over (`staged::machine`), so a
/// code generator outside the engine runs a staged row (`staged::value::exact_int32`) rather
/// than a copy of it.
pub fn scalar_machine<'a, 'b>(
    builder: &'a mut Builder<'b>,
) -> &'a mut impl quench_runtime::staged::machine::MachineScalar<Word = ir::Value> {
    builder
}

/// Whether a binary64 that holds an int32 or NaN for an absent value (`undefined`, `null`) holds the int32: the
/// union's tag, read off its word.
pub fn present(builder: &mut Builder<'_>, number: ir::Value) -> ir::Value {
    staged::present(builder, number)
}

/// The Number a relation or arithmetic reads an int32-or-absent word as: its int32, 0 for `null` (`ValueLayout::NULL_INT32`, whose
/// low half is 0), NaN for `undefined`.
pub fn optional_null_zero(builder: &mut Builder<'_>, word: ir::Value) -> ir::Value {
    staged::optional_null_zero(builder, word)
}

/// The Number a relation or arithmetic reads a Number-or-absent binary64 `number` as: 0 where it holds `null`
/// (`ValueLayout::NULL_NUMBER`), else itself (`undefined`'s NaN stays NaN).
pub fn null_as_zero(builder: &mut Builder<'_>, number: ir::Value) -> ir::Value {
    staged::null_as_zero(builder, number)
}

/// Whether an int32-or-absent word (`ValueLayout::ABSENT_INT32`) holds an int32.
pub fn optional_present(builder: &mut Builder<'_>, word: ir::Value) -> ir::Value {
    staged::optional_present(builder, word)
}

/// An int32-or-absent word as the Number it reads as: its int32, or NaN for `undefined` (and for `null` where an
/// operator that reads `null` as NaN never sees one, `ops::numeric`).
pub fn optional_number(builder: &mut Builder<'_>, word: ir::Value) -> ir::Value {
    staged::optional_number(builder, word)
}

/// An int32 as the int32-or-absent word (`staged::optional_of_int32`).
pub fn optional_of_int32(builder: &mut Builder<'_>, int32: ir::Value) -> ir::Value {
    staged::optional_of_int32(builder, int32)
}

/// `undefined`'s or `null`'s word as the int32-or-absent word (`staged::optional_of_absent`).
pub fn optional_of_absent(builder: &mut Builder<'_>, word: ir::Value) -> ir::Value {
    staged::optional_of_absent(builder, word)
}

/// A binary64 that holds an int32 or NaN for an absent value as the int32-or-absent word: `null`'s NaN
/// (`ValueLayout::NULL_NUMBER`) as `ValueLayout::NULL_INT32`, any other NaN as `undefined`'s `ValueLayout::ABSENT_INT32`.
pub fn optional_of_number(builder: &mut Builder<'_>, number: ir::Value) -> ir::Value {
    staged::optional_of_number(builder, number)
}

/// The IEEE bits of the binary64 `number`, which tell `undefined`'s NaN from `null`'s (`ValueLayout::NULL_NUMBER`).
pub fn number_bits(builder: &mut Builder<'_>, number: ir::Value) -> ir::Value {
    staged::number_bits(builder, number)
}

/// The binary64 whose IEEE bits are `bits` (`number_bits`'s inverse): a thrown Number's payload, read back.
pub fn number_from_bits(builder: &mut Builder<'_>, bits: ir::Value) -> ir::Value {
    staged::number_from_bits(builder, bits)
}

/// Whether the Number-or-absent binary64 `number` is `null` (`ValueLayout::NULL_NUMBER`).
pub fn null_number(builder: &mut Builder<'_>, number: ir::Value) -> ir::Value {
    staged::null_number(builder, number)
}

/// Whether two Number-or-absent binary64s are equal, strictly or loosely (`staged::absent_equal`).
pub fn absent_equal(
    builder: &mut Builder<'_>,
    operands: [ir::Value; 2],
    strict: bool,
) -> ir::Value {
    staged::absent_equal(builder, operands, strict)
}

/// An int32-or-absent word as the binary64 Number-or-absent value that holds it (`staged::optional_as_number`).
pub fn optional_as_number(builder: &mut Builder<'_>, word: ir::Value) -> ir::Value {
    staged::optional_as_number(builder, word)
}

/// `word` with `undefined` read as `null` (`staged::absent_as_null`).
pub fn absent_as_null(builder: &mut Builder<'_>, word: ir::Value) -> ir::Value {
    staged::absent_as_null(builder, word)
}

/// The binary64 of `absent` (`staged::absent_number`): `ValueLayout::UNDEFINED_NUMBER` or `ValueLayout::NULL_NUMBER`.
pub fn absent_number(builder: &mut Builder<'_>, absent: staged::Absent) -> ir::Value {
    staged::absent_number(builder, absent)
}

/// Whether a Number-or-undefined binary64 holds a Number (`staged::maybe_present`).
pub fn maybe_present(builder: &mut Builder<'_>, word: ir::Value) -> ir::Value {
    staged::maybe_present(builder, word)
}

/// A Number-or-undefined binary64 read as a Number, `undefined` as the canonical NaN (`staged::maybe_number`).
pub fn maybe_number(builder: &mut Builder<'_>, word: ir::Value) -> ir::Value {
    staged::maybe_number(builder, word)
}

/// `undefined`'s or `null`'s word as the Number-or-undefined binary64 (`staged::maybe_of_absent`).
pub fn maybe_of_absent(builder: &mut Builder<'_>, word: ir::Value) -> ir::Value {
    staged::maybe_of_absent(builder, word)
}

/// An int32-or-absent word as the Number-or-undefined binary64 (`staged::maybe_of_optional`).
pub fn maybe_of_optional(builder: &mut Builder<'_>, word: ir::Value) -> ir::Value {
    staged::maybe_of_optional(builder, word)
}

/// Whether two Number-or-undefined binary64s are equal, strictly or loosely (`staged::maybe_equal`).
pub fn maybe_equal(builder: &mut Builder<'_>, operands: [ir::Value; 2], strict: bool) -> ir::Value {
    staged::maybe_equal(builder, operands, strict)
}
