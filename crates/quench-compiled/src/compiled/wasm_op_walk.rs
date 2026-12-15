//! The walks over a Wasm instruction's operations, shared by the tiers that lower them: the u-jit
//! (`Emitter`, the values it emits) and the b-jit (`Rows`, the stencil rows it places). Each walk
//! names each variant of its operation family once; a sink answers each variant in its own terms.
//! The sink's answer type differs between tiers and families, so each family keeps its own trait.

use quench_runtime::bytecode::WideInstruction;
use quench_runtime::staged::wasm::Width;
use quench_runtime::staged::wasm_float::Float;
use quench_runtime::staged::wasm_gc::GcOp;
use quench_runtime::staged::wasm_memory::{Access, Memory};
use quench_runtime::staged::wasm_operation::{Form, WasmOperation};
use quench_runtime::staged::wasm_table_ops::TableOp;
use quench_runtime::wasm::conversion::ScalarConversionOperator;
use quench_runtime::wasm::float::{
    F64BinaryOperator as FloatBinary, F64UnaryOperator as FloatUnary,
};
use quench_runtime::wasm::integer::{I64BinaryOperator as Binary, I64UnaryOperator as Unary};

/// What a tier makes of each GC operation, in its own terms (`Out`). Each method is handed the
/// instruction, from which it reads the registers and the immediate its operation names.
pub(super) trait GcSink {
    type Out;

    /// A struct or array field access (`struct.get`, `array.set`, ...).
    fn field(&mut self, instruction: WideInstruction) -> Self::Out;

    /// `a = array.len b`, as an i32.
    fn array_length(&mut self, instruction: WideInstruction) -> Self::Out;

    /// `ref.is_null b` (a flag) or `ref.as_non_null b` (the reference, or its null trap).
    fn null(&mut self, instruction: WideInstruction) -> Self::Out;

    /// `a = b == c` on references, as an i32.
    fn reference_eq(&mut self, instruction: WideInstruction) -> Self::Out;

    /// `ref.test` (a flag) or `ref.cast` (the reference, or a cast failure), of the target
    /// `instruction` names.
    fn reference_test(&mut self, instruction: WideInstruction) -> Self::Out;

    /// An allocating operation (`struct.new`, `array.new*`, `ref.i31`, ...) at `pc`.
    fn allocating(&mut self, pc: usize, instruction: WideInstruction) -> Self::Out;
}

/// `sink`'s answer for `op` at `pc`, the GC operation of `instruction`.
pub(super) fn gc<S: GcSink>(
    sink: &mut S,
    pc: usize,
    instruction: WideInstruction,
    op: GcOp,
) -> S::Out {
    match op {
        GcOp::Field => sink.field(instruction),
        GcOp::ArrayLength => sink.array_length(instruction),
        GcOp::Null => sink.null(instruction),
        GcOp::Equal => sink.reference_eq(instruction),
        GcOp::Test => sink.reference_test(instruction),
        GcOp::Allocating => sink.allocating(pc, instruction),
    }
}

/// What a tier makes of each linear-memory step, in its own terms (`Out`). Each method is handed
/// the instruction, from which it reads the registers and the immediate its step names.
pub(super) trait MemorySink {
    type Out;

    /// `a = load[c + imm]` of the access `access`.
    fn load(&mut self, instruction: WideInstruction, access: Access) -> Self::Out;

    /// `store[c + imm] = a` of the access `access`.
    fn store(&mut self, instruction: WideInstruction, access: Access) -> Self::Out;

    /// `a = memory.size`, in pages.
    fn size(&mut self, instruction: WideInstruction) -> Self::Out;

    /// `a = memory.grow c`, the memory's size in pages before, or the failure word.
    fn grow(&mut self, instruction: WideInstruction) -> Self::Out;

    /// `memory.fill`: the destination in the pair's first register, the byte in `b`, the length in `c`.
    fn fill(&mut self, instruction: WideInstruction) -> Self::Out;

    /// `memory.copy`: the pair's destination and source, its length in `c`.
    fn copy(&mut self, instruction: WideInstruction) -> Self::Out;
}

/// `sink`'s answer for `step`, the linear-memory step of `instruction`.
pub(super) fn memory<S: MemorySink>(
    sink: &mut S,
    instruction: WideInstruction,
    step: Memory,
) -> S::Out {
    match step {
        Memory::Load(access) => sink.load(instruction, access),
        Memory::Store(access) => sink.store(instruction, access),
        Memory::Size => sink.size(instruction),
        Memory::Grow => sink.grow(instruction),
        Memory::Fill => sink.fill(instruction),
        Memory::Copy => sink.copy(instruction),
    }
}

/// What a tier makes of each table operation, in its own terms (`Out`). Each method is handed the
/// `pc` and the instruction, from which it reads the registers, the immediate and the bindings
/// its operation names.
pub(super) trait TableSink {
    type Out;

    /// `data.drop` or `elem.drop`: the segment bound at the instruction's immediate is dropped.
    fn drop_segment(&mut self, pc: usize, instruction: WideInstruction, op: TableOp) -> Self::Out;

    /// `a = table.get b[c]`, the reference of the element.
    fn get(&mut self, pc: usize, instruction: WideInstruction, op: TableOp) -> Self::Out;

    /// `a = table.size b`, or `a = table.grow b`: an i32, the size before the grow or -1.
    fn size_or_grow(&mut self, pc: usize, instruction: WideInstruction, op: TableOp) -> Self::Out;

    /// `table.set`, `table.fill`, `table.copy`, `table.init` or `memory.init`: a write with no
    /// result.
    fn update(&mut self, pc: usize, instruction: WideInstruction, op: TableOp) -> Self::Out;
}

/// `sink`'s answer for `op` at `pc`, the table operation of `instruction`.
pub(super) fn table<S: TableSink>(
    sink: &mut S,
    pc: usize,
    instruction: WideInstruction,
    op: TableOp,
) -> S::Out {
    match op {
        TableOp::SegmentDrop => sink.drop_segment(pc, instruction, op),
        TableOp::Get => sink.get(pc, instruction, op),
        TableOp::Size | TableOp::Grow => sink.size_or_grow(pc, instruction, op),
        TableOp::Set | TableOp::Fill | TableOp::Copy | TableOp::Init | TableOp::MemoryInit => {
            sink.update(pc, instruction, op)
        }
    }
}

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
