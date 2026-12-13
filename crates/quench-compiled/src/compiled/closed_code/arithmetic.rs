//! The integer arithmetic and word reshaping of a closed function's int64 and int32 values.
use super::*;
use crate::compiled::emit_machine::raw;
use cranelift_frontend::FunctionBuilder;
use quench_runtime::staged::machine::{Binary, Lane, MachineScalar, Relation, Unary};

/// The int32 `value` plus one.
pub fn incremented(builder: &mut FunctionBuilder<'_>, value: ir::Value) -> ir::Value {
    raw(builder).raw_binary_imm(Binary::Add, value, 1)
}

pub fn sign_extended(builder: &mut FunctionBuilder<'_>, int32: ir::Value) -> ir::Value {
    raw(builder).raw_unary(Unary::SignExtend(Lane::I64), int32)
}

/// The int64 `value` plus `by`.
pub fn offset(builder: &mut FunctionBuilder<'_>, value: ir::Value, by: i64) -> ir::Value {
    raw(builder).raw_binary_imm(Binary::Add, value, by)
}

/// The int64 `first` less `second`.
pub fn difference(
    builder: &mut FunctionBuilder<'_>,
    first: ir::Value,
    second: ir::Value,
) -> ir::Value {
    raw(builder).raw_binary(Binary::Sub, first, second)
}

/// The int64 `value` times `by`.
pub fn scaled(builder: &mut FunctionBuilder<'_>, value: ir::Value, by: i64) -> ir::Value {
    raw(builder).raw_binary_imm(Binary::Mul, value, by)
}

/// The int64 `first` plus `second`.
pub fn sum(builder: &mut FunctionBuilder<'_>, first: ir::Value, second: ir::Value) -> ir::Value {
    raw(builder).raw_binary(Binary::Add, first, second)
}

/// The int32 low word of the int64 `wide`, which holds an int32 by its fact.
pub fn truncated(builder: &mut FunctionBuilder<'_>, wide: ir::Value) -> ir::Value {
    raw(builder).raw_unary(Unary::Narrow(Lane::I32), wide)
}

/// Whether the int64 `value` is at least 0, as a boolean byte (a loop's reach over its iterations).
pub fn non_negative(builder: &mut FunctionBuilder<'_>, value: ir::Value) -> ir::Value {
    raw(builder).raw_compare_imm(Relation::SignedGreaterEqual, value, 0)
}

/// The int64 tests `first` and `second` both hold (each is 0 or 1).
pub fn conjoin(
    builder: &mut FunctionBuilder<'_>,
    first: ir::Value,
    second: ir::Value,
) -> ir::Value {
    raw(builder).raw_binary(Binary::And, first, second)
}

/// A count a word holds that its fact proves below 2^31 (a line's length), as its int32.
pub fn count(builder: &mut FunctionBuilder<'_>, word: ir::Value) -> ir::Value {
    raw(builder).raw_unary(Unary::Narrow(Lane::I32), word)
}

/// Whether `word` is 0, as a boolean byte (an iterator result's `done`, its line's address null past the last).
pub fn is_null(builder: &mut FunctionBuilder<'_>, word: ir::Value) -> ir::Value {
    raw(builder).raw_compare_imm(Relation::Equal, word, 0)
}
