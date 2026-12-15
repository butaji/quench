//! The transfer of one instruction's step through an analysis state: each family's register
//! effects, answered once per family by `WasmTier`.

use super::*;
use quench_runtime::staged::wasm_atomic::Atomic;
use quench_runtime::staged::wasm_call::Call;
use quench_runtime::staged::wasm_exception::Exception;
use quench_runtime::staged::wasm_gc::GcOp;
use quench_runtime::staged::wasm_instance::Instance;
use quench_runtime::staged::wasm_memory::Memory;
use quench_runtime::staged::wasm_simd::Simd;
use quench_runtime::staged::wasm_step::WasmTier;
use quench_runtime::staged::wasm_table_ops::TableOp;

/// One instruction's transfer: the analysis that checks it, the function and state it applies to,
/// the callable functions, the function's memory register and slot, and the result type a flow
/// step checks. Each answer is `Some` where the instruction has a compiled denotation.
pub(super) struct Transfer<'t, 'a> {
    pub(super) analysis: &'t Analysis<'a>,
    pub(super) function: &'t Function,
    pub(super) state: &'t mut AnalysisState,
    pub(super) callable: &'t quench_runtime::bitset::BitSet,
    pub(super) memory: (Option<Register>, &'t mut Option<u32>),
    pub(super) result: Option<quench_runtime::WasmType>,
}

impl WasmTier for Transfer<'_, '_> {
    type Out = Option<()>;

    fn numeric(
        &mut self,
        _pc: usize,
        instruction: WideInstruction,
        operation: quench_runtime::staged::wasm_operation::WasmOperation,
    ) -> Self::Out {
        let registers = self.function.registers;
        let value = |state: &AnalysisState, register: Register| {
            wasm_instance_stage::value_kind(state.get(register, registers)?)
        };
        wasm_stage::transfer(self.state, registers, instruction, operation, value)
    }

    fn instance(&mut self, _pc: usize, instruction: WideInstruction, step: Instance) -> Self::Out {
        self.analysis.transfer_instance(
            self.function,
            instruction,
            self.state,
            step,
            (self.memory.0, &mut *self.memory.1),
        )
    }

    fn memory(&mut self, _pc: usize, instruction: WideInstruction, step: Memory) -> Self::Out {
        self.analysis.transfer_memory(
            self.function,
            instruction,
            self.state,
            step,
            (self.memory.0, *self.memory.1),
        )
    }

    fn flow(&mut self, _pc: usize, instruction: WideInstruction, flow: Flow) -> Self::Out {
        self.analysis
            .transfer_flow(self.function, instruction, self.state, flow, self.result)
    }

    fn call(&mut self, _pc: usize, instruction: WideInstruction, call: Call) -> Self::Out {
        self.analysis
            .transfer_call(self.function, instruction, self.state, call, self.callable)
    }

    fn table(&mut self, _pc: usize, instruction: WideInstruction, op: TableOp) -> Self::Out {
        self.analysis.transfer_table(
            self.function,
            instruction,
            self.state,
            op,
            (self.memory.0, *self.memory.1),
        )
    }

    fn simd(&mut self, _pc: usize, instruction: WideInstruction, step: Simd) -> Self::Out {
        self.analysis.transfer_simd(
            self.function,
            instruction,
            self.state,
            step,
            (self.memory.0, &mut *self.memory.1),
        )
    }

    fn gc(&mut self, _pc: usize, instruction: WideInstruction, op: GcOp) -> Self::Out {
        self.analysis
            .transfer_gc(self.function, instruction, self.state, op)
    }

    fn exception(&mut self, _pc: usize, instruction: WideInstruction, op: Exception) -> Self::Out {
        self.analysis
            .transfer_exception(self.function, instruction, self.state, op)
    }

    fn atomic(&mut self, _pc: usize, _instruction: WideInstruction, _op: Atomic) -> Self::Out {
        None
    }
}
