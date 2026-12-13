//! The representations of a Number-or-absent value: a binary64 that holds an int32, NaN or the bits of `null`,
//! and the int32-or-absent word that holds the same value, with `undefined` and `null` told apart.
use super::*;
use crate::compiled::emit_machine::{of_in_lane, raw};
use cranelift_frontend::FunctionBuilder;
use quench_runtime::staged::machine::{Binary, Lane, MachineScalar, Relation, Unary};

/// The integer constant `bits` of type `ty` (an int32, a word, a byte).
pub fn constant(builder: &mut FunctionBuilder<'_>, ty: ir::Type, bits: i64) -> ir::Value {
    raw(builder).raw_const(of_in_lane(ty), bits)
}

/// The binary64 constant `value`.
pub fn number(builder: &mut FunctionBuilder<'_>, value: f64) -> ir::Value {
    raw(builder).raw_const(Lane::F64, value.to_bits() as i64)
}

/// An int32 widened to the binary64 that holds it exactly (the join of an int32 fact and a Number one).
pub fn widen(builder: &mut FunctionBuilder<'_>, int32: ir::Value) -> ir::Value {
    raw(builder).raw_unary(Unary::FromSigned(Lane::F64), int32)
}

/// A binary64 a fact proves an int32 (a relation held of an int32 or `undefined`, which NaN fails) as that int32.
pub fn narrow(builder: &mut FunctionBuilder<'_>, number: ir::Value) -> ir::Value {
    raw(builder).raw_unary(Unary::ToSignedSaturating(Lane::I32), number)
}

/// `builder` as the scalar machine the staged rows are written over (`staged::machine`), so a
/// code generator outside the engine runs a staged row (`staged::value::exact_int32`) rather
/// than a copy of it.
pub fn scalar_machine<'a, 'b>(
    builder: &'a mut FunctionBuilder<'b>,
) -> &'a mut impl quench_runtime::staged::machine::MachineScalar<Word = ir::Value> {
    crate::compiled::emit_machine::raw(builder)
}

/// Whether a binary64 that holds an int32 or NaN for an absent value (`undefined`, `null`) holds the int32: the
/// union's tag, read off its word.
pub fn present(builder: &mut FunctionBuilder<'_>, number: ir::Value) -> ir::Value {
    raw(builder).raw_compare(Relation::FloatEqual, number, number)
}

/// The Number a relation or arithmetic reads an int32-or-absent word as: its int32, 0 for `null` (`NULL_INT32`, whose
/// low half is 0), NaN for `undefined`.
pub fn optional_null_zero(builder: &mut FunctionBuilder<'_>, word: ir::Value) -> ir::Value {
    let int32 = raw(builder).raw_unary(Unary::Narrow(Lane::I32), word);
    let value = widen(builder, int32);
    let nan = number(builder, f64::NAN);
    let undefined = raw(builder).raw_compare_imm(Relation::Equal, word, ABSENT_INT32);
    raw(builder).raw_select(undefined, nan, value)
}

/// The Number a relation or arithmetic reads a Number-or-absent binary64 `number` as: 0 where it holds `null`
/// (`NULL_NUMBER`), else itself (`undefined`'s NaN stays NaN).
pub fn null_as_zero(builder: &mut FunctionBuilder<'_>, number: ir::Value) -> ir::Value {
    let null = null_number(builder, number);
    // The bits of +0.0 are 0.
    let zero = raw(builder).raw_const(Lane::F64, 0);
    raw(builder).raw_select(null, zero, number)
}

/// Whether an int32-or-absent word (`ABSENT_INT32`) holds an int32.
pub fn optional_present(builder: &mut FunctionBuilder<'_>, word: ir::Value) -> ir::Value {
    // A sign-extended int32 is at least `i32::MIN`; both absent words lie below it.
    raw(builder).raw_compare_imm(Relation::SignedGreaterEqual, word, i64::from(i32::MIN))
}

/// An int32-or-absent word as the Number it reads as: its int32, or NaN for `undefined` (and for `null` where an
/// operator that reads `null` as NaN never sees one, `ops::numeric`).
pub fn optional_number(builder: &mut FunctionBuilder<'_>, word: ir::Value) -> ir::Value {
    let int32 = raw(builder).raw_unary(Unary::Narrow(Lane::I32), word);
    let value = widen(builder, int32);
    let nan = number(builder, f64::NAN);
    let present = optional_present(builder, word);
    raw(builder).raw_select(present, value, nan)
}

/// A binary64 that holds an int32 or NaN for an absent value as the int32-or-absent word: `null`'s NaN
/// (`NULL_NUMBER`) as `NULL_INT32`, any other NaN as `undefined`'s `ABSENT_INT32`.
pub fn optional_of_number(builder: &mut FunctionBuilder<'_>, number: ir::Value) -> ir::Value {
    let int32 = raw(builder).raw_unary(Unary::ToSignedSaturating(Lane::I32), number);
    let word = raw(builder).raw_unary(Unary::SignExtend(Lane::I64), int32);
    let null = null_number(builder, number);
    let (null_word, undefined_word) = (
        raw(builder).raw_const(Lane::I64, NULL_INT32),
        raw(builder).raw_const(Lane::I64, ABSENT_INT32),
    );
    let absent = raw(builder).raw_select(null, null_word, undefined_word);
    let present = present(builder, number);
    raw(builder).raw_select(present, word, absent)
}

/// The IEEE bits of the binary64 `number`, which tell `undefined`'s NaN from `null`'s (`NULL_NUMBER`).
pub fn number_bits(builder: &mut FunctionBuilder<'_>, number: ir::Value) -> ir::Value {
    raw(builder).raw_unary(Unary::Bitcast(Lane::I64), number)
}

/// Whether the Number-or-absent binary64 `number` is `null` (`NULL_NUMBER`).
pub fn null_number(builder: &mut FunctionBuilder<'_>, number: ir::Value) -> ir::Value {
    let bits = number_bits(builder, number);
    raw(builder).raw_compare_imm(Relation::Equal, bits, NULL_NUMBER as i64)
}

/// Whether two Number-or-absent binary64s are equal, strictly or loosely: equal numbers (NaN is no number such a value
/// holds), or, strictly, one absent value twice (its NaN's bits, `undefined`'s or `null`'s `NULL_NUMBER`), loosely,
/// any two absent values (`undefined == null`).
pub fn absent_equal(
    builder: &mut FunctionBuilder<'_>,
    [left, right]: [ir::Value; 2],
    strict: bool,
) -> ir::Value {
    let numbers = raw(builder).raw_compare(Relation::FloatEqual, left, right);
    let absent = if strict {
        let bits = [number_bits(builder, left), number_bits(builder, right)];
        raw(builder).raw_compare(Relation::Equal, bits[0], bits[1])
    } else {
        let (left_absent, right_absent) = (
            raw(builder).raw_compare(Relation::FloatUnordered, left, left),
            raw(builder).raw_compare(Relation::FloatUnordered, right, right),
        );
        raw(builder).raw_binary(Binary::And, left_absent, right_absent)
    };
    raw(builder).raw_binary(Binary::Or, numbers, absent)
}

/// An int32-or-absent word as the binary64 Number-or-absent value that holds it: its int32, `null`'s NaN
/// (`NULL_NUMBER`) for `NULL_INT32`, `undefined`'s for `ABSENT_INT32`. A conversion of the value, which keeps `null`
/// apart, where `optional_number` is a read of it.
pub fn optional_as_number(builder: &mut FunctionBuilder<'_>, word: ir::Value) -> ir::Value {
    let value = optional_number(builder, word);
    let null = raw(builder).raw_compare_imm(Relation::Equal, word, NULL_INT32);
    let null_value = raw(builder).raw_const(Lane::F64, NULL_NUMBER as i64);
    raw(builder).raw_select(null, null_value, value)
}

/// `word`, an object's address, `null`'s 0 or `undefined`'s `UNDEFINED_WORD`, with `undefined` read as `null`: the one
/// word a loose equality or a truthiness test reads both as. An object's address is word aligned (its low bit is 0),
/// so clearing the low bit keeps it and makes `undefined` `null`: one instruction, no compare.
pub fn absent_as_null(builder: &mut FunctionBuilder<'_>, word: ir::Value) -> ir::Value {
    raw(builder).raw_binary_imm(Binary::And, word, !UNDEFINED_WORD)
}
