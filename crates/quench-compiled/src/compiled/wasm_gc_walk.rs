//! The walk over a Wasm instruction's GC operations, shared by the tiers that lower them: the
//! u-jit (`Emitter`, the values it emits) and the b-jit (`Rows`, the stencil rows it places). The
//! walk names each `GcOp` variant once; a sink answers each variant in its own terms.

use quench_runtime::bytecode::WideInstruction;
use quench_runtime::staged::wasm_gc::GcOp;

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
