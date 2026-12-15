//! The Wasm tier's numeric operations: the lowering and analysis of every `WasmOperation`
//! through the staged rules (`staged::wasm::integer_binary`, `staged::wasm_float`), so traps and
//! their order are the interpreter's. The operators themselves are the machine's
//! (`emit_machine`). The variant walk is `wasm_numeric_walk`'s; `Emitter` is its u-jit sink.
use super::wasm_numeric_walk::{NumericSink, numeric};
use super::{AnalysisState, Emitter, Kind, Slot};
use quench_emit::codegen::ir;
use quench_runtime::WasmType;
use quench_runtime::bytecode::Register;
use quench_runtime::bytecode::WideInstruction;
use quench_runtime::staged::machine::MachineStage;
use quench_runtime::staged::wasm::{Width, integer_binary};
use quench_runtime::staged::wasm_float::{Float, convert, float_binary};
use quench_runtime::staged::wasm_operation::{Form, Operand, WasmOperation};
use quench_runtime::wasm::conversion::ScalarConversionOperator;
use quench_runtime::wasm::float::{
    F64BinaryOperator as FloatBinary, F64UnaryOperator as FloatUnary,
};
use quench_runtime::wasm::integer::{I64BinaryOperator as Binary, I64UnaryOperator as Unary};
use std::convert::Infallible;

/// The value of a result a stage with no exit cannot fail.
pub fn infallible<T>(result: Result<T, Infallible>) -> T {
    result.unwrap_or_else(|never| match never {})
}

impl Emitter<'_, '_> {
    /// `operator` at `width`, whose traps leave through the function's trap blocks.
    pub fn integer(
        &mut self,
        operator: Binary,
        width: Width,
        left: ir::Value,
        right: ir::Value,
    ) -> ir::Value {
        integer_binary(self.machine(), operator, width, left, right)
            .unwrap_or_else(|never| match never {})
    }

    /// Lowers `operation`; whether control continues to the next instruction.
    pub fn operation(
        &mut self,
        pc: usize,
        instruction: WideInstruction,
        operation: WasmOperation,
    ) -> bool {
        let value = numeric(self, instruction, operation);
        if operation.writes() {
            self.write_typed(instruction.register_a(), operation.result_type(), value);
        }
        if operation.jumps() {
            self.branch(pc, value, instruction.jump_target() as usize, pc + 1);
            return false;
        }
        true
    }
}

/// The u-jit's numeric values: each operation reads its operands at the types the operation takes
/// (`WasmOperation::reads`, `operand_type`) and emits its value.
impl NumericSink for Emitter<'_, '_> {
    type Out = ir::Value;

    fn binary(
        &mut self,
        instruction: WideInstruction,
        operator: Binary,
        width: Width,
        form: Form,
    ) -> ir::Value {
        let left = self.read_typed(form.left(instruction), width.ty());
        let right = match form.right(instruction) {
            Operand::Constant(value) => self.constant(width, value),
            Operand::Register(register) => self.read_typed(register, width.ty()),
        };
        self.integer(operator, width, left, right)
    }

    fn unary(&mut self, instruction: WideInstruction, operator: Unary, width: Width) -> ir::Value {
        let left = self.read_typed(instruction.register_b(), width.ty());
        self.operate_unary(operator, width, left)
    }

    fn test(&mut self, instruction: WideInstruction, nonzero: bool) -> ir::Value {
        let left = self.read_typed(instruction.register_a(), WasmType::I32);
        if nonzero {
            left
        } else {
            self.operate_unary(Unary::EqualZero, Width::I32, left)
        }
    }

    fn add_branch(&mut self, instruction: WideInstruction) -> ir::Value {
        let left = self.read_typed(instruction.register_b(), WasmType::I32);
        let addend = self.constant(Width::I32, i64::from(instruction.c() as i16));
        self.integer(Binary::Add, Width::I32, left, addend)
    }

    fn bit_field(&mut self, instruction: WideInstruction) -> ir::Value {
        let left = self.read_typed(instruction.register_b(), WasmType::I32);
        let shift = self.constant(Width::I32, i64::from(instruction.c() as i16));
        let shifted = self.integer(Binary::ShiftRightUnsigned, Width::I32, left, shift);
        let mask = self.constant(Width::I32, i64::from(instruction.imm() as i32));
        self.integer(Binary::And, Width::I32, shifted, mask)
    }

    fn float_binary(
        &mut self,
        instruction: WideInstruction,
        operator: FloatBinary,
        float: Float,
    ) -> ir::Value {
        let left = self.read_typed(instruction.register_b(), float.ty());
        let right = self.read_typed(instruction.register_c(), float.ty());
        float_binary(self.machine(), operator, float, left, right)
    }

    fn float_unary(
        &mut self,
        instruction: WideInstruction,
        operator: FloatUnary,
        float: Float,
    ) -> ir::Value {
        let left = self.read_typed(instruction.register_b(), float.ty());
        self.operate_float_unary(operator, float, left)
    }

    fn convert(
        &mut self,
        instruction: WideInstruction,
        operator: ScalarConversionOperator,
    ) -> ir::Value {
        let left = self.read_typed(instruction.register_b(), WasmOperation::Convert { operator }.operand_type());
        convert(self.machine(), operator, left).unwrap_or_else(|never| match never {})
    }
}

/// Checks the registers `operation` reads hold its operand type, and records the one it writes;
/// `value` reads a register's integer kind.
pub fn transfer(
    state: &mut AnalysisState,
    registers: u16,
    instruction: WideInstruction,
    operation: WasmOperation,
    value: impl Fn(&AnalysisState, Register) -> Option<Kind>,
) -> Option<()> {
    let operand = Kind::of(operation.operand_type())?;
    let holds = |state: &AnalysisState, register: Register| {
        (value(state, register)? == operand).then_some(())
    };
    let (left, right) = operation.reads(instruction);
    holds(state, left)?;
    if let Some(right) = right {
        holds(state, right)?;
    }
    if !operation.writes() {
        return Some(());
    }
    state.set(
        instruction.register_a(),
        registers,
        Slot::Value(Kind::of(operation.result_type())?),
    )
}
