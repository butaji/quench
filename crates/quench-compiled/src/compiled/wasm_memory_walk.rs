//! The walk over a Wasm instruction's linear-memory steps, shared by the tiers that lower them: the
//! u-jit (`Emitter`, the values it emits) and the b-jit (`Rows`, the stencil rows it places). The
//! walk names each `Memory` variant once; a sink answers each variant in its own terms.

use quench_runtime::bytecode::WideInstruction;
use quench_runtime::staged::wasm_memory::{Access, Memory};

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
