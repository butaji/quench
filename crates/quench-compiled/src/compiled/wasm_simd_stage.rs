//! The Wasm tier's vectors: the primitives of `WasmSimd` as Cranelift vector instructions (a
//! native row) or a callout of the operator's kernel, the vector registers, and the lowering
//! and analysis of each `Simd` step. A vector access checks and moves through the staged memory
//! rules (`load_vector`, `store_vector`).

use super::wasm_instance_stage::value_kind;
use super::wasm_stage::infallible;
use super::{
    Analysis, AnalysisState, Emitter, Kind, SIMD_KERNEL_LEFT, SIMD_KERNEL_RESULT,
    SIMD_KERNEL_RIGHT, SIMD_KERNEL_WORDS, Slot, VECTOR_IR,
};
use quench_emit::codegen::ir::{self, types};
use quench_emit::Variable;
use quench_runtime::WasmType;
use quench_runtime::bytecode::{Function, WideInstruction};
use quench_runtime::staged::wasm_table_rules;
use quench_runtime::staged::wasm_access_check::ReservationProof;
use quench_runtime::staged::wasm_memory::{WasmMemory, effective_address};
use quench_runtime::staged::wasm_memory_vector::{load_vector, store_vector};
use quench_runtime::staged::wasm_simd::{Lanes, Native, Simd, WasmSimd, native_of, simd, simd_scalar};
use quench_runtime::wasm::V128_BYTES;
use quench_runtime::wasm::simd::SimdKernel;
use quench_runtime::bytecode::Register;

impl WasmSimd for Emitter<'_, '_> {
    type Value = ir::Value;
    type Scalar = ir::Value;

    fn constant_vector(&mut self, bits: u128) -> ir::Value {
        wasm_table_rules::vector_immediate(self.machine(), bits)
    }

    /// One machine instruction with exactly the row's semantics.
    fn vector_native(
        &mut self,
        native: Native,
        left: ir::Value,
        right: Option<ir::Value>,
    ) -> ir::Value {
        wasm_table_rules::operation_in_lane(self.machine(), native, left, right)
    }

    /// The operator's own kernel (`SimdKernel::apply_bits`), which the interpreter runs too.
    fn vector_kernel(
        &mut self,
        selector: u32,
        left: ir::Value,
        right: Option<ir::Value>,
    ) -> ir::Value {
        self.kernel(selector, left, right)
    }

    fn scalar_kernel(
        &mut self,
        selector: u32,
        left: ir::Value,
        right: Option<ir::Value>,
    ) -> ir::Value {
        self.kernel(selector, left, right)
    }

    fn vector_shuffle(
        &mut self,
        lanes: [u8; V128_BYTES],
        left: ir::Value,
        right: ir::Value,
    ) -> ir::Value {
        wasm_table_rules::vector_shuffle_lanes(self.machine(), lanes, left, right)
    }
}

impl Emitter<'_, '_> {
    /// The kernel callout: the operands go to words, `compiled_simd_kernel` computes, and the
    /// result comes back typed by the kernel (a vector, or a scalar of its result type).
    fn kernel(&mut self, selector: u32, left: ir::Value, right: Option<ir::Value>) -> ir::Value {
        let slot = self.kernel_words();
        let signature = quench_emit::call_signature::typed_signature(
            self.call_conv,
            &[types::I64, types::I64],
            &[],
        );
        let signature = self.body.core.builder.import_signature(signature);
        wasm_table_rules::kernel_call(
            self.machine(),
            crate::compiled::slow_paths::EngineSlowPath::SimdKernel,
            signature,
            slot,
            (left, right),
            selector,
            (SIMD_KERNEL_LEFT, SIMD_KERNEL_RIGHT, SIMD_KERNEL_RESULT),
        )
    }

    /// The SIMD variable of `register`.
    fn vector(&mut self, register: Register) -> Variable {
        let index = register.index();
        if self.vectors.len() <= index {
            self.vectors.resize(index + 1, None);
        }
        if let Some(variable) = self.vectors[index] {
            return variable;
        }
        let variable = self.body.core.builder.declare_var(VECTOR_IR);
        self.vectors[index] = Some(variable);
        variable
    }

    pub fn read_vector(&mut self, register: Register) -> ir::Value {
        let variable = self.vector(register);
        self.body.core.builder.use_var(variable)
    }

    /// Define `register` as the vector `value`, of any lane shape.
    pub fn write_vector(&mut self, register: Register, value: ir::Value) {
        let value = wasm_table_rules::vector_view(self.machine(), Lanes::Bits, value);
        let variable = self.vector(register);
        self.known.retain(|(known, _)| *known != register);
        self.body.core.builder.def_var(variable, value);
    }

    /// The stack slot of the kernel callout's words, made at the first callout.
    fn kernel_words(&mut self) -> ir::StackSlot {
        if let Some(slot) = self.simd_words {
            return slot;
        }
        let word = types::I64.bytes();
        let slot = self
            .body
            .core
            .builder
            .create_sized_stack_slot(ir::StackSlotData::new(
                ir::StackSlotKind::ExplicitSlot,
                SIMD_KERNEL_WORDS as u32 * word,
                V128_BYTES.trailing_zeros() as u8,
            ));
        self.simd_words = Some(slot);
        slot
    }

    /// An operand of type `ty` in `register`: a vector, or a scalar in its integer view.
    fn simd_operand(&mut self, register: Register, ty: WasmType) -> ir::Value {
        match ty {
            WasmType::V128 => self.read_vector(register),
            ty => self.read(register, Kind::of(ty).expect("planned")),
        }
    }

    /// The reservation proof of the access at `pc` when its 32-bit address the guard reservation
    /// proves in range; `None` otherwise, and for a memory that is not guarded.
    fn vector_proof(&self, pc: usize) -> Option<ReservationProof> {
        if self.plan.operand(pc) == Slot::Memory32Address {
            self.reservation()
        } else {
            None
        }
    }

    /// Lowers a vector step.
    pub fn simd(&mut self, pc: usize, instruction: WideInstruction, step: Simd) {
        match step {
            Simd::Operator { selector } => self.vector_operator(instruction, selector),
            Simd::Shuffle => self.simd_shuffle(instruction),
            Simd::Address => self.simd_address(instruction),
            Simd::Load => self.simd_load(pc, instruction),
            Simd::Store => self.simd_store(pc, instruction),
        }
    }

    /// A vector shuffle: its two vector operands shuffled by the lanes of its constant.
    fn simd_shuffle(&mut self, instruction: WideInstruction) {
        let (a, b, c) = (instruction.register_a(), instruction.register_b(), instruction.register_c());
        let lanes = self
            .analysis
            .shuffle_lanes(instruction.constant_index())
            .expect("planned");
        let (left, right) = (self.read_vector(b), self.read_vector(c));
        let value = self.vector_shuffle(lanes, left, right);
        self.write_vector(a, value);
    }

    /// The effective address of a memory access: its base plus the offset of its constant.
    fn simd_address(&mut self, instruction: WideInstruction) {
        let (a, b) = (instruction.register_a(), instruction.register_b());
        let offset = self
            .analysis
            .memory_offset(instruction.constant_index())
            .expect("planned");
        let address = self.read(b, Kind::I32);
        let value = effective_address(self, address, offset);
        self.write(a, Kind::I64, value);
    }

    /// A vector load at the index in `c`, under the proof of the access at `pc`.
    fn simd_load(&mut self, pc: usize, instruction: WideInstruction) {
        let (a, c) = (instruction.register_a(), instruction.register_c());
        let index = self.read(c, Kind::I64);
        let proof = self.vector_proof(pc);
        let value = infallible(load_vector(self, index, 0, proof));
        self.write_vector(a, value);
    }

    /// A vector store of `a` at the index in `c`, under the proof of the access at `pc`.
    fn simd_store(&mut self, pc: usize, instruction: WideInstruction) {
        let (a, c) = (instruction.register_a(), instruction.register_c());
        let index = self.read(c, Kind::I64);
        let proof = self.vector_proof(pc);
        let value = self.read_vector(a);
        infallible(store_vector(self, index, 0, value, proof));
    }

    fn vector_operator(&mut self, instruction: WideInstruction, selector: u32) {
        let (kernel, lane) = SimdKernel::of(selector).expect("planned");
        let left = self.simd_operand(instruction.register_b(), kernel.left);
        let right = kernel
            .right
            .map(|ty| self.simd_operand(instruction.register_c(), ty));
        match kernel.result_type(lane) {
            WasmType::V128 => {
                let value = simd(self, selector, native_of(selector), left, right);
                self.write_vector(instruction.register_a(), value);
            }
            ty => {
                let value = simd_scalar(self, selector, left, right);
                self.write(instruction.register_a(), Kind::of(ty).expect("planned"), value);
            }
        }
    }
}

/// Checks `register` holds a scalar of `kind`.
fn holds_kind(state: &AnalysisState, registers: u16, register: Register, kind: Kind) -> Option<()> {
    (value_kind(state.get(register, registers)?)? == kind).then_some(())
}

/// Checks `register` holds a vector.
fn holds_vector(state: &AnalysisState, registers: u16, register: Register) -> Option<()> {
    (state.get(register, registers)? == Slot::Vector).then_some(())
}

/// Checks `register` holds an operand of type `ty`.
fn holds_operand(state: &AnalysisState, registers: u16, register: Register, ty: WasmType) -> Option<()> {
    match ty {
        WasmType::V128 => holds_vector(state, registers, register),
        ty => holds_kind(state, registers, register, Kind::of(ty)?),
    }
}

impl Analysis<'_> {
    /// Checks a vector step reads vectors where it must and its memory through the function's
    /// memory, and applies its register writes.
    pub fn transfer_simd(
        &self,
        function: &Function,
        instruction: WideInstruction,
        state: &mut AnalysisState,
        step: Simd,
        memory: (Option<Register>, &mut Option<u32>),
    ) -> Option<()> {
        let (memory_register, memory_slot) = memory;
        if let Some(named) = step.memory(instruction) {
            self.vector_memory(function, state, named, memory_register, memory_slot)?;
        }
        match step {
            Simd::Address | Simd::Load | Simd::Store => {
                self.transfer_access(function, instruction, state, step)
            }
            Simd::Shuffle | Simd::Operator { .. } => {
                self.transfer_lanes(function, instruction, state, step)
            }
        }
    }

    /// A vector access: a 32-bit address plus the access's offset, as 64 bits so the sum cannot
    /// wrap, which a load or store then reads as a 64-bit address.
    fn transfer_access(
        &self,
        function: &Function,
        instruction: WideInstruction,
        state: &mut AnalysisState,
        step: Simd,
    ) -> Option<()> {
        let registers = function.registers;
        let a = instruction.register_a();
        match step {
            Simd::Address => {
                self.memory_offset(instruction.constant_index())?;
                holds_kind(state, registers, instruction.register_b(), Kind::I32)?;
                state.set(a, registers, Slot::Memory32Address)
            }
            Simd::Load => {
                holds_kind(state, registers, instruction.register_c(), Kind::I64)?;
                state.set(a, registers, Slot::Vector)
            }
            _ => {
                holds_kind(state, registers, instruction.register_c(), Kind::I64)?;
                holds_vector(state, registers, a)
            }
        }
    }

    /// A shuffle or an operator: operands of the types the operator's kernel names.
    fn transfer_lanes(
        &self,
        function: &Function,
        instruction: WideInstruction,
        state: &mut AnalysisState,
        step: Simd,
    ) -> Option<()> {
        let registers = function.registers;
        let (a, b, c) = (instruction.register_a(), instruction.register_b(), instruction.register_c());
        let Simd::Operator { selector } = step else {
            self.shuffle_lanes(instruction.constant_index())?;
            holds_vector(state, registers, b)?;
            holds_vector(state, registers, c)?;
            return state.set(a, registers, Slot::Vector);
        };
        let (kernel, lane) = SimdKernel::of(selector)?;
        holds_operand(state, registers, b, kernel.left)?;
        if let Some(right) = kernel.right {
            holds_operand(state, registers, c, right)?;
        }
        let result = match kernel.result_type(lane) {
            WasmType::V128 => Slot::Vector,
            ty => Slot::Value(Kind::of(ty)?),
        };
        state.set(a, registers, result)
    }
}
