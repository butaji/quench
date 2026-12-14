//! The integer arithmetic and word reshaping of a closed function's int64 and int32 values, as Cranelift builder
//! entries of `quench_runtime::staged::closed_numbers`.
use super::*;

use quench_emit::Builder;
use quench_runtime::staged::closed_numbers as staged;

pub fn sign_extended(builder: &mut Builder<'_>, int32: ir::Value) -> ir::Value {
    staged::sign_extended(builder, int32)
}
