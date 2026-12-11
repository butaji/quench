//! The Math rows of the closed projection: `call_native::math_of_operands` run by the Cranelift Emit stage over a
//! residual builder. A residual's call of a Math row lowers through this entry, so the row's operation is the one the
//! staged rows define (no second Cranelift mapping).

use crate::compiled::object_slots::Emit;
use cranelift_codegen::ir;
use cranelift_frontend::FunctionBuilder;
use quench_runtime::staged::call_native::{MathCall, math_of_operands};
use quench_runtime::staged::numeric::Domain;

/// The Math row `call` of the binary64 words `operands`, emitted into `builder`: its result word and its domain.
/// `None` where the row does not cover the call or its operand count (the caller declines).
pub fn math_row(
    builder: &mut FunctionBuilder<'_>,
    call: MathCall,
    operands: &[ir::Value],
) -> Option<(Domain, ir::Value)> {
    let mut stage = Emit {
        builder,
        property_values: None,
        gate: None,
        payload: None,
    };
    math_of_operands(&mut stage, call, operands)
}

/// ToInt32 of the binary64 word `number`, emitted into `builder` as the total conversion every int32 row of the
/// closed projection takes (`staged::int32::int32_of_double`): the int32 word `Math.imul` multiplies.
pub fn int32_of_number(builder: &mut FunctionBuilder<'_>, number: ir::Value) -> ir::Value {
    let mut stage = Emit {
        builder,
        property_values: None,
        gate: None,
        payload: None,
    };
    quench_runtime::staged::int32::int32_of_double(&mut stage, number)
}
