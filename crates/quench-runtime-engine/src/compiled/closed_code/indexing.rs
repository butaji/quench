//! The bounds tests of an element access: an int32, a Number or a 64-bit key against an array's length, and
//! the index each reads at, clamped where the access is absent.
use super::*;
use cranelift_codegen::ir::{InstBuilder, condcodes::IntCC};
use cranelift_frontend::FunctionBuilder;

/// Whether the int32 `key` lies in `0..length` (words): the one comparison a read of an element tests.
pub fn in_bounds(
    builder: &mut FunctionBuilder<'_>,
    key: ir::Value,
    length: ir::Value,
) -> ir::Value {
    builder.ins().icmp(IntCC::UnsignedLessThan, key, length)
}

/// An int32 `key` against an array of `length` words: the index it reads at (`key` where it lies in `0..length`, else
/// 0, so the load stays in the array) and whether it lies there, the tag a read selects its element or `undefined` by.
pub fn bounded_index(
    builder: &mut FunctionBuilder<'_>,
    key: ir::Value,
    length: ir::Value,
) -> (ir::Value, ir::Value) {
    let within = in_bounds(builder, key, length);
    let zero = builder.ins().iconst(ir::types::I32, 0);
    (builder.ins().select(within, key, zero), within)
}

/// A Number `key`'s int32 truncation, and whether it converts back to the key exactly (an integer: -0 names element 0,
/// NaN none).
fn integral_truncation(
    builder: &mut FunctionBuilder<'_>,
    key: ir::Value,
) -> (ir::Value, ir::Value) {
    let truncated = builder.ins().fcvt_to_sint_sat(ir::types::I32, key);
    let back = builder.ins().fcvt_from_sint(ir::types::F64, truncated);
    (
        truncated,
        builder
            .ins()
            .fcmp(cranelift_codegen::ir::condcodes::FloatCC::Equal, back, key),
    )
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
    (truncated, builder.ins().band(integral, within))
}

/// `number_test` with the index clamped to 0 where absent, so a fixed literal's load stays in the array.
pub fn bounded_number_index(
    builder: &mut FunctionBuilder<'_>,
    key: ir::Value,
    length: ir::Value,
) -> (ir::Value, ir::Value) {
    let (truncated, integral) = integral_truncation(builder, key);
    let within = in_bounds(builder, truncated, length);
    let zero = builder.ins().iconst(ir::types::I32, 0);
    let index = builder.ins().select(within, truncated, zero);
    let present = builder.ins().band(integral, within);
    (builder.ins().select(present, index, zero), present)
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
    let zero = builder.ins().iconst(ir::types::I32, 0);
    (builder.ins().select(within, index, zero), within)
}

/// The 64-bit key a Number that is an integer or an infinity (`Val::Integer`) names: its value, saturated past `i64`
/// (an infinity or a magnitude past 2^63 lies past every array, as the saturated word does).
pub fn integer_key(builder: &mut FunctionBuilder<'_>, key: ir::Value) -> ir::Value {
    builder.ins().fcvt_to_sint_sat(ir::types::I64, key)
}

/// Whether the 64-bit key `wide` lies in `0..length` (an int32 count of words): one unsigned compare.
pub fn wide_in_bounds(
    builder: &mut FunctionBuilder<'_>,
    wide: ir::Value,
    length: ir::Value,
) -> ir::Value {
    let bound = builder.ins().uextend(ir::types::I64, length);
    builder.ins().icmp(IntCC::UnsignedLessThan, wide, bound)
}

/// The int32 index of the 64-bit key `wide`, where it lies within an array's int32 length.
pub fn narrowed_index(builder: &mut FunctionBuilder<'_>, wide: ir::Value) -> ir::Value {
    builder.ins().ireduce(ir::types::I32, wide)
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
    let first = builder.ins().iadd_imm_s(base, low);
    let far = builder.ins().iadd(base, reach);
    let far = builder.ins().iadd_imm_s(far, high);
    let from_start = builder
        .ins()
        .icmp_imm_s(IntCC::SignedGreaterThanOrEqual, first, 0);
    let before_end = builder.ins().icmp(IntCC::SignedLessThan, far, length);
    builder.ins().band(from_start, before_end)
}
