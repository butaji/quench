//! The linear-memory steps of the b-jit's Wasm functions, as the rows of `quench-bjit/stencils/
//! wasm_rows_memory.rs`: the loads and stores (`MEMORY_LOAD`-family rows, `plan::access_rows`) and
//! the bulk steps `memory.size`, `memory.fill` and `memory.copy` on the frame's memory
//! (`MEMORY_SIZE`, `MEMORY_FILL`, `MEMORY_COPY`). `plan()` tries the walk `wasm_memory_walk` makes
//! for these, then `memory.grow`'s row (`wasm_stitch_instance.rs`).
//!
//! Only the frame's memory has rows. A stitched function binds no other memory (`plan` rejects
//! such a binding, and a binding of the frame's memory places nothing), so every memory register
//! a bulk step names holds the frame's memory. `memory.grow` has no row here: it calls the VM.

use super::{Planned, Rows, codes, plan, row, slot};
use crate::compiled_prelude::Register;
use crate::compiled::wasm_memory_walk::MemorySink;
use crate::compiled::wasm_stitch::EXTRA_HOLE;
use quench_runtime::bytecode::{Register, WideInstruction};
use quench_runtime::staged::wasm_memory::Access;

/// The b-jit's linear-memory rows: each step's planned rows, or `None` for a step these rows do
/// not run (`memory.grow`, which `instance_op` plans).
impl MemorySink for Rows<'_, '_> {
    type Out = Option<Vec<Planned>>;

    fn load(&mut self, instruction: WideInstruction, access: Access) -> Self::Out {
        plan::access_rows(instruction, codes::LOAD, access)
    }

    fn store(&mut self, instruction: WideInstruction, access: Access) -> Self::Out {
        plan::access_rows(instruction, codes::STORE, access)
    }

    /// `a = memory.size b`: the memory in `b` is not read; the result goes to hole 0.
    fn size(&mut self, instruction: WideInstruction) -> Self::Out {
        Some(vec![row(
            (codes::MEMORY_SIZE, 0, codes::W64, codes::REGISTER),
            [slot(instruction.register_a()), 0, 0],
            None,
        )])
    }

    fn grow(&mut self, _instruction: WideInstruction) -> Self::Out {
        None
    }

    /// `memory.fill`: the memory in `a`, the byte in `b`, the length in `c`, the destination in
    /// the pair's first register. The row's holes: destination (A), byte (B), length (fourth).
    fn fill(&mut self, instruction: WideInstruction) -> Self::Out {
        let (destination, _) = instruction.register_pair();
        let mut planned = row(
            (codes::MEMORY_FILL, 0, codes::W64, codes::REGISTER),
            [0, slot(destination), slot(instruction.register_b())],
            None,
        );
        planned = with_length(planned, instruction.register_c());
        Some(vec![planned])
    }

    /// `memory.copy`: the memories in `a` and `b` (both the frame's), the length in `c`, the
    /// destination and source in the pair. The row's holes: destination (A), source (B), length.
    fn copy(&mut self, instruction: WideInstruction) -> Self::Out {
        let (destination, source) = instruction.register_pair();
        let mut planned = row(
            (codes::MEMORY_COPY, 0, codes::W64, codes::REGISTER),
            [0, slot(destination), slot(source)],
            None,
        );
        planned = with_length(planned, instruction.register_c());
        Some(vec![planned])
    }
}

/// The row `planned` with its extra hole set to the length in `length`, which the fill and copy rows read last.
fn with_length(mut planned: Planned, length: Register) -> Planned {
    planned.holes[EXTRA_HOLE] = slot(length);
    planned
}
