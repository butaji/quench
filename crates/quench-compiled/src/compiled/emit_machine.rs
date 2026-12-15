//! The Wasm tier's machine: `Emitter` is the operator layer (`MachineStage`) over its builder's
//! primitives, which `quench_emit` implements and which hold every instruction the tier emits. The
//! tier-level traits (`WasmStage`) name `MachineStage` as their supertrait, so the emitter forwards
//! it; each operator is the builder's.

use super::Emitter;
use quench_emit::codegen::ir;
use quench_runtime::WasmTrap;
use quench_runtime::staged::machine::{Machine, MachineStage};
use quench_runtime::staged::wasm::Width;
use quench_runtime::staged::wasm_float::{Float, Truncation};
use quench_runtime::wasm::conversion::ScalarConversionOperator;
use quench_runtime::wasm::float::{F64BinaryOperator as FloatBinary, F64UnaryOperator as FloatUnary};
use quench_runtime::wasm::integer::{I64BinaryOperator as IntegerBinary, I64UnaryOperator as IntegerUnary};
use std::convert::Infallible;

pub use quench_emit::machine::of_in_lane;

quench_runtime::projection!(Emitter<'_, '_> => Emit);

impl Machine for Emitter<'_, '_> {
    type Word = ir::Value;

    fn operate(&mut self, operator: IntegerBinary, width: Width, left: ir::Value, right: ir::Value) -> ir::Value {
        self.machine().operate(operator, width, left, right)
    }

    fn convert(&mut self, operator: ScalarConversionOperator, value: ir::Value) -> ir::Value {
        self.machine().convert(operator, value)
    }
}

impl MachineStage for Emitter<'_, '_> {
    type Exit = Infallible;

    fn constant(&mut self, width: Width, value: i64) -> ir::Value {
        self.machine().constant(width, value)
    }

    fn operate_unary(&mut self, operator: IntegerUnary, width: Width, value: ir::Value) -> ir::Value {
        self.machine().operate_unary(operator, width, value)
    }

    fn operate_float(&mut self, operator: FloatBinary, float: Float, left: ir::Value, right: ir::Value) -> ir::Value {
        self.machine().operate_float(operator, float, left, right)
    }

    fn operate_float_unary(&mut self, operator: FloatUnary, float: Float, value: ir::Value) -> ir::Value {
        self.machine().operate_float_unary(operator, float, value)
    }

    fn float_unordered(&mut self, float: Float, left: ir::Value, right: ir::Value) -> ir::Value {
        self.machine().float_unordered(float, left, right)
    }

    fn float_constant(&mut self, float: Float, bits: u64) -> ir::Value {
        self.machine().float_constant(float, bits)
    }

    fn select(&mut self, flag: ir::Value, taken: ir::Value, other: ir::Value) -> ir::Value {
        self.machine().select(flag, taken, other)
    }

    fn truncation_overflows(&mut self, truncation: Truncation, value: ir::Value) -> ir::Value {
        self.machine().truncation_overflows(truncation, value)
    }

    fn trap_when(&mut self, flag: ir::Value, trap: WasmTrap) -> Result<(), Infallible> {
        self.machine().trap_when(flag, trap)
    }
}
