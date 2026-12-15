//! The walk over a Wasm instruction's numeric operations, shared by the tiers that lower them: the
//! u-jit (`Emitter`, the values it emits) and the b-jit (`Rows`, the stencil rows it places). The
//! walk names each `WasmOperation` variant once; a sink answers each variant in its own terms.

use quench_runtime::bytecode::WideInstruction;
use quench_runtime::staged::wasm::Width;
use quench_runtime::staged::wasm_float::Float;
use quench_runtime::staged::wasm_operation::{Form, WasmOperation};
use quench_runtime::wasm::conversion::ScalarConversionOperator;
use quench_runtime::wasm::float::{
    F64BinaryOperator as FloatBinary, F64UnaryOperator as FloatUnary,
};
use quench_runtime::wasm::integer::{I64BinaryOperator as Binary, I64UnaryOperator as Unary};

/// What a tier makes of each numeric operation, in its own terms (`Out`). Each method is handed the
/// instruction, from which it reads the registers and constants its operation names.
pub(super) trait NumericSink {
    type Out;

    /// `a = b op c` on a scalar of `width`, `form` naming the right operand.
    fn binary(
        &mut self,
        instruction: WideInstruction,
        operator: Binary,
        width: Width,
        form: Form,
    ) -> Self::Out;

    /// `a = op b` on a scalar of `width`.
    fn unary(&mut self, instruction: WideInstruction, operator: Unary, width: Width) -> Self::Out;

    /// A jump where the i32 `a` is nonzero, or zero where `nonzero` is false.
    fn test(&mut self, instruction: WideInstruction, nonzero: bool) -> Self::Out;

    /// `a = b + c` on i32, jumping where the sum is nonzero.
    fn add_branch(&mut self, instruction: WideInstruction) -> Self::Out;

    /// `a = (b >> c) & imm` on i32, a bit-field extract.
    fn bit_field(&mut self, instruction: WideInstruction) -> Self::Out;

    /// `a = b op c` on floats.
    fn float_binary(
        &mut self,
        instruction: WideInstruction,
        operator: FloatBinary,
        float: Float,
    ) -> Self::Out;

    /// `a = op b` on a float.
    fn float_unary(
        &mut self,
        instruction: WideInstruction,
        operator: FloatUnary,
        float: Float,
    ) -> Self::Out;

    /// `a = op b`, a conversion between scalar types.
    fn convert(
        &mut self,
        instruction: WideInstruction,
        operator: ScalarConversionOperator,
    ) -> Self::Out;
}

/// `sink`'s answer for `operation`, the numeric operation of `instruction`.
pub(super) fn numeric<S: NumericSink>(
    sink: &mut S,
    instruction: WideInstruction,
    operation: WasmOperation,
) -> S::Out {
    match operation {
        WasmOperation::Binary {
            operator,
            width,
            form,
        } => sink.binary(instruction, operator, width, form),
        WasmOperation::Unary { operator, width } => sink.unary(instruction, operator, width),
        WasmOperation::Test { nonzero } => sink.test(instruction, nonzero),
        WasmOperation::AddBranch => sink.add_branch(instruction),
        WasmOperation::BitField => sink.bit_field(instruction),
        WasmOperation::FloatBinary { operator, float } => {
            sink.float_binary(instruction, operator, float)
        }
        WasmOperation::FloatUnary { operator, float } => {
            sink.float_unary(instruction, operator, float)
        }
        WasmOperation::Convert { operator } => sink.convert(instruction, operator),
    }
}
