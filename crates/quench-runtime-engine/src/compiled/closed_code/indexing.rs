//! The bounds tests of an element access: an int32, a Number or a 64-bit key against an array's length, and
//! the index each reads at, clamped where the access is absent.
use super::*;
use crate::compiled::emit_machine::raw;
use cranelift_frontend::FunctionBuilder;
use quench_runtime::staged::machine::{Binary, Lane, MachineScalar, Relation, Unary};

/// Whether the int32 `key` lies in `0..length` (words): the one comparison a read of an element tests.
pub fn in_bounds(
    builder: &mut FunctionBuilder<'_>,
    key: ir::Value,
    length: ir::Value,
) -> ir::Value {
    raw(builder).raw_compare(Relation::UnsignedLess, key, length)
}

/// An int32 `key` against an array of `length` words: the index it reads at (`key` where it lies in `0..length`, else
/// 0, so the load stays in the array) and whether it lies there, the tag a read selects its element or `undefined` by.
pub fn bounded_index(
    builder: &mut FunctionBuilder<'_>,
    key: ir::Value,
    length: ir::Value,
) -> (ir::Value, ir::Value) {
    let within = in_bounds(builder, key, length);
    let machine = raw(builder);
    let zero = machine.raw_const(Lane::I32, 0);
    (machine.raw_select(within, key, zero), within)
}

/// A Number `key`'s int32 truncation, and whether it converts back to the key exactly (an integer: -0 names element 0,
/// NaN none).
fn integral_truncation(
    builder: &mut FunctionBuilder<'_>,
    key: ir::Value,
) -> (ir::Value, ir::Value) {
    let machine = raw(builder);
    let truncated = machine.raw_unary(Unary::ToSignedSaturating(Lane::I32), key);
    let back = machine.raw_unary(Unary::FromSigned(Lane::F64), truncated);
    (truncated, machine.raw_compare(Relation::FloatEqual, back, key))
}

/// A Number `key` against an array of `length` words, unclamped: the int32 index it reads at (valid where `present`)
/// and whether it names an element there, an integer in `0..length`.
pub fn number_test(
    builder: &mut FunctionBuilder<'_>,
    key: ir::Value,
    length: ir::Value,
) -> (ir::Value, ir::Value) {
    let (truncated, integral) = integral_truncation(builder, key);
    let within = in_bounds(builder, truncated, length);
    (truncated, raw(builder).raw_binary(Binary::And, integral, within))
}

/// `number_test` with the index clamped to 0 where absent, so a fixed literal's load stays in the array.
pub fn bounded_number_index(
    builder: &mut FunctionBuilder<'_>,
    key: ir::Value,
    length: ir::Value,
) -> (ir::Value, ir::Value) {
    let (truncated, present) = number_test(builder, key, length);
    let machine = raw(builder);
    let zero = machine.raw_const(Lane::I32, 0);
    (machine.raw_select(present, truncated, zero), present)
}

/// A Number `key` that is an integer or an infinity (`Val::Integer`), against an array of `length` words: the int32
/// index it reads at (`key` where it lies in `0..length`, else 0, valid where `present`) and whether it lies there. The
/// conversion is the key's value saturated (no NaN, no fraction), so one unsigned compare of the 64-bit value tests the bounds.
pub fn integer_index(
    builder: &mut FunctionBuilder<'_>,
    key: ir::Value,
    length: ir::Value,
) -> (ir::Value, ir::Value) {
    let wide = integer_key(builder, key);
    let within = wide_in_bounds(builder, wide, length);
    let index = narrowed_index(builder, wide);
    let machine = raw(builder);
    let zero = machine.raw_const(Lane::I32, 0);
    (machine.raw_select(within, index, zero), within)
}

/// The 64-bit key a Number that is an integer or an infinity (`Val::Integer`) names: its value, saturated past `i64`
/// (an infinity or a magnitude past 2^63 lies past every array, as the saturated word does).
pub fn integer_key(builder: &mut FunctionBuilder<'_>, key: ir::Value) -> ir::Value {
    raw(builder).raw_unary(Unary::ToSignedSaturating(Lane::I64), key)
}

/// Whether the 64-bit key `wide` lies in `0..length` (an int32 count of words): one unsigned compare.
pub fn wide_in_bounds(
    builder: &mut FunctionBuilder<'_>,
    wide: ir::Value,
    length: ir::Value,
) -> ir::Value {
    let machine = raw(builder);
    let bound = machine.raw_unary(Unary::ZeroExtend(Lane::I64), length);
    machine.raw_compare(Relation::UnsignedLess, wide, bound)
}

/// The int32 index of the 64-bit key `wide`, where it lies within an array's int32 length.
pub fn narrowed_index(builder: &mut FunctionBuilder<'_>, wide: ir::Value) -> ir::Value {
    raw(builder).raw_unary(Unary::Narrow(Lane::I32), wide)
}

/// Whether every key `base + low` and `base + reach + high` lies in `0..length` (int64 words, signed): the entry
/// guard of an access whose key advances by `reach` over the loop's iterations (`reach` 0 where it does not).
pub fn keys_within(
    builder: &mut FunctionBuilder<'_>,
    base: ir::Value,
    reach: ir::Value,
    (low, high): (i64, i64),
    length: ir::Value,
) -> ir::Value {
    let machine = raw(builder);
    let first = machine.raw_binary_imm(Binary::Add, base, low);
    let far = machine.raw_binary(Binary::Add, base, reach);
    let far = machine.raw_binary_imm(Binary::Add, far, high);
    let from_start = machine.raw_compare_imm(Relation::SignedGreaterEqual, first, 0);
    let before_end = machine.raw_compare(Relation::SignedLess, far, length);
    machine.raw_binary(Binary::And, from_start, before_end)
}
