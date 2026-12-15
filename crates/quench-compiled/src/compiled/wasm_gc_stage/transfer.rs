//! The register-state transfer of the Wasm GC steps (the analysis's operand checks and result
//! kinds), and the field-access decoding that both the analysis and the emitter read.

use super::*;
use crate::compiled::wasm_instance_stage::value_kind;
use crate::compiled::{Analysis, AnalysisState, Slot};
use quench_runtime::bytecode::{Function, Op};
use quench_runtime::wasm::gc::GcFieldValue;

/// The register kind a field's word takes; `None` for a vector, which no tier reads.
pub fn field_kind(field: GcField) -> Option<Kind> {
    match field.value() {
        GcFieldValue::Narrow => Some(Kind::I32),
        GcFieldValue::Wide => Some(Kind::I64),
        GcFieldValue::Reference => Some(Kind::Reference),
        GcFieldValue::Vector => None,
    }
}

/// Whether a field access names a struct's field, whose index its tag holds, rather than an
/// array element, whose index is a register.
pub fn structure_access(op: Op) -> bool {
    matches!(
        GcStep::of(op),
        Some(GcStep::StructGet { .. } | GcStep::StructSet)
    )
}

/// The registers of a field access, as the interpreter reads them: the reference, the array index
/// (`None` for a struct) and the data register, which a write stores and a read writes.
pub fn field_registers(
    instruction: WideInstruction,
    write: bool,
    structure: bool,
) -> (Register, Option<Register>, Register) {
    match (structure, write) {
        (true, true) => (instruction.register_a(), None, instruction.register_b()),
        (true, false) => (instruction.register_b(), None, instruction.register_a()),
        (false, true) => (instruction.register_a(), Some(instruction.register_b()), instruction.register_c()),
        (false, false) => (instruction.register_b(), Some(instruction.register_c()), instruction.register_a()),
    }
}

/// Whether `register` holds a word of `kind`: the operand check of a GC step.
fn operand(state: &AnalysisState, registers: u16, register: Register, kind: Kind) -> Option<()> {
    (value_kind(state.get(register, registers)?)? == kind).then_some(())
}

/// A field access's operands and result: its reference, its index where it is an array's, and its
/// data, which a read gives its result register and a write must hold of the field's kind.
fn transfer_field(
    registers: u16,
    instruction: WideInstruction,
    state: &mut AnalysisState,
) -> Option<()> {
    let field = GcField::from_tag(instruction.imm())?;
    let scalar = field_kind(field)?;
    let write = GcStep::of(instruction.op())?.field()?.1 == GcFieldAccess::Write;
    let (reference, index, data) =
        field_registers(instruction, write, structure_access(instruction.op()));
    operand(state, registers, reference, Kind::Reference)?;
    if let Some(index) = index {
        operand(state, registers, index, Kind::I32)?;
    }
    if write {
        operand(state, registers, data, scalar)
    } else {
        state.set(data, registers, Slot::Value(scalar))
    }
}

impl Analysis<'_> {
    /// Checks a GC step and gives its result the kind its operation returns: references are
    /// `Reference` words, a reference test's and a length's operands as named, and a field write's
    /// value the kind of its storage. An allocating operation checks its own operands
    /// (`transfer_allocating`).
    pub fn transfer_gc(
        &self,
        function: &Function,
        instruction: WideInstruction,
        state: &mut AnalysisState,
        op: GcOp,
    ) -> Option<()> {
        self.callouts.then_some(())?;
        let registers = function.registers;
        let reference = |state: &AnalysisState, register: Register| {
            operand(state, registers, register, Kind::Reference)
        };
        match op {
            GcOp::Field => transfer_field(registers, instruction, state),
            GcOp::ArrayLength => {
                reference(state, instruction.register_b())?;
                state.set(instruction.register_a(), registers, Slot::Value(Kind::I32))
            }
            GcOp::Null => transfer_null(registers, instruction, state),
            GcOp::Equal => {
                reference(state, instruction.register_b())?;
                reference(state, instruction.register_c())?;
                state.set(instruction.register_a(), registers, Slot::Value(Kind::I32))
            }
            GcOp::Test => {
                self.vm.programs.wasm_signatures(self.program)?;
                reference(state, instruction.register_b())?;
                state.set(
                    instruction.register_a(),
                    registers,
                    Slot::Value(Self::test_result(instruction)),
                )
            }
            GcOp::Allocating => self.transfer_allocating(function, instruction, state),
        }
    }
}

/// The register state after a null test or cast (`GcOp::Null`): its result, and the reference it reads.
fn transfer_null(
    registers: u16,
    instruction: WideInstruction,
    state: &mut AnalysisState,
) -> Option<()> {
    operand(state, registers, instruction.register_b(), Kind::Reference)?;
    if GcStep::of(instruction.op()) == Some(GcStep::AsNonNull) {
        NonNullCheck::from_tag(instruction.imm())?;
    }
    let result = if GcStep::of(instruction.op()) == Some(GcStep::IsNull) {
        Kind::I32
    } else {
        Kind::Reference
    };
    state.set(instruction.register_a(), registers, Slot::Value(result))
}
