//! The representations of a Number-or-absent value: a binary64 that holds an int32, NaN or the bits of `null`,
//! and the int32-or-absent word that holds the same value, with `undefined` and `null` told apart.
use super::*;
use cranelift_codegen::ir::{InstBuilder, condcodes::FloatCC, condcodes::IntCC};
use cranelift_frontend::FunctionBuilder;

/// The integer constant `bits` of type `ty` (an int32, a word, a byte).
pub fn constant(builder: &mut FunctionBuilder<'_>, ty: ir::Type, bits: i64) -> ir::Value {
    builder.ins().iconst(ty, bits)
}

/// The binary64 constant `number`.
pub fn number(builder: &mut FunctionBuilder<'_>, number: f64) -> ir::Value {
    builder.ins().f64const(number)
}

/// An int32 widened to the binary64 that holds it exactly (the join of an int32 fact and a Number one).
pub fn widen(builder: &mut FunctionBuilder<'_>, int32: ir::Value) -> ir::Value {
    builder.ins().fcvt_from_sint(ir::types::F64, int32)
}

/// A binary64 a fact proves an int32 (a relation held of an int32 or `undefined`, which NaN fails) as that int32.
pub fn narrow(builder: &mut FunctionBuilder<'_>, number: ir::Value) -> ir::Value {
    builder.ins().fcvt_to_sint_sat(ir::types::I32, number)
}

/// A binary64's int32 truncation, and whether that int32 holds it exactly: its IEEE bits again, so neither a value past
/// int32 nor `-0` (whose bits differ from `+0`'s) passes. A field that holds integers as int32s checks a store by it.
pub fn exact_int32(builder: &mut FunctionBuilder<'_>, number: ir::Value) -> (ir::Value, ir::Value) {
    let int32 = narrow(builder, number);
    let back = widen(builder, int32);
    let (bits, back_bits) = (number_bits(builder, number), number_bits(builder, back));
    (
        int32,
        builder.ins().icmp(
            cranelift_codegen::ir::condcodes::IntCC::Equal,
            bits,
            back_bits,
        ),
    )
}

/// Whether a binary64 that holds an int32 or NaN for an absent value (`undefined`, `null`) holds the int32: the
/// union's tag, read off its word.
pub fn present(builder: &mut FunctionBuilder<'_>, number: ir::Value) -> ir::Value {
    builder.ins().fcmp(
        cranelift_codegen::ir::condcodes::FloatCC::Ordered,
        number,
        number,
    )
}

/// The Number a relation or arithmetic reads an int32-or-absent word as: its int32, 0 for `null` (`NULL_INT32`, whose
/// low half is 0), NaN for `undefined`.
pub fn optional_null_zero(builder: &mut FunctionBuilder<'_>, word: ir::Value) -> ir::Value {
    let int32 = builder.ins().ireduce(ir::types::I32, word);
    let number = builder.ins().fcvt_from_sint(ir::types::F64, int32);
    let nan = builder.ins().f64const(f64::NAN);
    let undefined = builder.ins().icmp_imm_s(IntCC::Equal, word, ABSENT_INT32);
    builder.ins().select(undefined, nan, number)
}

/// The Number a relation or arithmetic reads a Number-or-absent binary64 `number` as: 0 where it holds `null`
/// (`NULL_NUMBER`), else itself (`undefined`'s NaN stays NaN).
pub fn null_as_zero(builder: &mut FunctionBuilder<'_>, number: ir::Value) -> ir::Value {
    let null = null_number(builder, number);
    let zero = builder.ins().f64const(0.0);
    builder.ins().select(null, zero, number)
}

/// Whether an int32-or-absent word (`ABSENT_INT32`) holds an int32.
pub fn optional_present(builder: &mut FunctionBuilder<'_>, word: ir::Value) -> ir::Value {
    // A sign-extended int32 is at least `i32::MIN`; both absent words lie below it.
    builder
        .ins()
        .icmp_imm_s(IntCC::SignedGreaterThanOrEqual, word, i64::from(i32::MIN))
}

/// An int32-or-absent word as the Number it reads as: its int32, or NaN for `undefined` (and for `null` where an
/// operator that reads `null` as NaN never sees one, `ops::numeric`).
pub fn optional_number(builder: &mut FunctionBuilder<'_>, word: ir::Value) -> ir::Value {
    let int32 = builder.ins().ireduce(ir::types::I32, word);
    let number = builder.ins().fcvt_from_sint(ir::types::F64, int32);
    let nan = builder.ins().f64const(f64::NAN);
    let present = optional_present(builder, word);
    builder.ins().select(present, number, nan)
}

/// A binary64 that holds an int32 or NaN for an absent value as the int32-or-absent word: `null`'s NaN
/// (`NULL_NUMBER`) as `NULL_INT32`, any other NaN as `undefined`'s `ABSENT_INT32`.
pub fn optional_of_number(builder: &mut FunctionBuilder<'_>, number: ir::Value) -> ir::Value {
    let int32 = builder.ins().fcvt_to_sint_sat(ir::types::I32, number);
    let word = builder.ins().sextend(ir::types::I64, int32);
    let null = null_number(builder, number);
    let (null_word, undefined_word) = (
        builder.ins().iconst(ir::types::I64, NULL_INT32),
        builder.ins().iconst(ir::types::I64, ABSENT_INT32),
    );
    let absent = builder.ins().select(null, null_word, undefined_word);
    let present = present(builder, number);
    builder.ins().select(present, word, absent)
}

/// The IEEE bits of the binary64 `number`, which tell `undefined`'s NaN from `null`'s (`NULL_NUMBER`).
pub fn number_bits(builder: &mut FunctionBuilder<'_>, number: ir::Value) -> ir::Value {
    builder.ins().bitcast(
        ir::types::I64,
        cranelift_codegen::ir::MemFlagsData::new(),
        number,
    )
}

/// Whether the Number-or-absent binary64 `number` is `null` (`NULL_NUMBER`).
pub fn null_number(builder: &mut FunctionBuilder<'_>, number: ir::Value) -> ir::Value {
    let bits = number_bits(builder, number);
    builder
        .ins()
        .icmp_imm_u(IntCC::Equal, bits, NULL_NUMBER as i64)
}

/// Whether two Number-or-absent binary64s are equal, strictly or loosely: equal numbers (NaN is no number such a value
/// holds), or, strictly, one absent value twice (its NaN's bits, `undefined`'s or `null`'s `NULL_NUMBER`), loosely,
/// any two absent values (`undefined == null`).
pub fn absent_equal(
    builder: &mut FunctionBuilder<'_>,
    [left, right]: [ir::Value; 2],
    strict: bool,
) -> ir::Value {
    let numbers = builder.ins().fcmp(FloatCC::Equal, left, right);
    let absent = if strict {
        let bits = [number_bits(builder, left), number_bits(builder, right)];
        builder.ins().icmp(IntCC::Equal, bits[0], bits[1])
    } else {
        let (left_absent, right_absent) = (
            builder.ins().fcmp(FloatCC::Unordered, left, left),
            builder.ins().fcmp(FloatCC::Unordered, right, right),
        );
        builder.ins().band(left_absent, right_absent)
    };
    builder.ins().bor(numbers, absent)
}

/// An int32-or-absent word as the binary64 Number-or-absent value that holds it: its int32, `null`'s NaN
/// (`NULL_NUMBER`) for `NULL_INT32`, `undefined`'s for `ABSENT_INT32`. A conversion of the value, which keeps `null`
/// apart, where `optional_number` is a read of it.
pub fn optional_as_number(builder: &mut FunctionBuilder<'_>, word: ir::Value) -> ir::Value {
    let number = optional_number(builder, word);
    let null = builder.ins().icmp_imm_s(IntCC::Equal, word, NULL_INT32);
    let null_number = builder.ins().f64const(f64::from_bits(NULL_NUMBER));
    builder.ins().select(null, null_number, number)
}

/// `word`, an object's address, `null`'s 0 or `undefined`'s `UNDEFINED_WORD`, with `undefined` read as `null`: the one
/// word a loose equality or a truthiness test reads both as. An object's address is word aligned (its low bit is 0),
/// so clearing the low bit keeps it and makes `undefined` `null`: one instruction, no compare.
pub fn absent_as_null(builder: &mut FunctionBuilder<'_>, word: ir::Value) -> ir::Value {
    builder.ins().band_imm_s(word, !UNDEFINED_WORD)
}
