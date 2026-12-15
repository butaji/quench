//! The table, element-segment and data-segment operations of the b-jit's Wasm functions
//! (`Step::Table`, `TableOp`): each one a VM callout row (`call_w_21_<OP>_1_0`,
//! `quench-bjit/stencils/wasm_rows_callout.rs`). The callout is `table_op_callout`, the one
//! the u-jit's `Emitter::table` calls, with the same request encoding, the same word operands,
//! the same result handling and the same status, so the two tiers share one semantics.
//!
//! The bindings a table or segment names come from the function's full plan (`World::table_bindings`),
//! as the u-jit reads them (`Plan::operand`, `Plan::seconds`). No operation grows memory: the
//! callout runs no Wasm code, and `memory.init` writes without growing, so the rows need no
//! `World::memory_stable` gate. Every row reloads the memory length after its callout (`reload_memory`).
//!
//! A child of `wasm_stitch` (`#[path]`), so it names `wasm_stitch`'s helpers through `super`.

use super::{Planned, Rows, World, leak, slot};
use crate::compiled::CONTEXT_MEMORY_LENGTH;
use crate::compiled::wasm_stitch::{HIGH_HALF_SHIFT, REQUEST_IMM_SHIFT, REQUEST_SECOND_SHIFT};
use crate::compiled::wasm_table_walk::TableSink;
use quench_bjit::padded_holes;
use quench_bjit::wasm as codes;
use quench_runtime::bytecode::Register;
use quench_runtime::bytecode::WideInstruction;
use quench_runtime::staged::wasm_table_ops::TableOp;

/// The frame offset of `register`, or the absent offset for none.
fn offset(register: Option<Register>) -> Option<u32> {
    match register {
        None => Some(codes::CALLOUT_ABSENT),
        Some(register) => u32::try_from(slot(register)).ok(),
    }
}

/// Two 32-bit values in one hole: `low` in bits 0..32, `high` in 32..64.
fn pack(low: u32, high: u32) -> u64 {
    u64::from(low) | u64::from(high) << HIGH_HALF_SHIFT
}

/// The first and second bindings the operation at `pc` names (`World::table_bindings`), the
/// second zero where it names none.
fn bindings(world: &World<'_>, pc: usize) -> Option<(u32, u32)> {
    let (first, second) = (world.table_bindings)(pc)?;
    Some((first?, second.unwrap_or(0)))
}

/// The rows of the callout of `op` at `instruction`, its bindings `(first, second)` and the OP
/// bits `flags`, or `None` where a binding, or an offset a 32-bit hole cannot hold, has no row.
fn callout(
    world: &World<'_>,
    instruction: WideInstruction,
    op: TableOp,
    (first, second): (u32, u32),
    flags: u32,
) -> Option<Vec<Planned>> {
    // The request's binding fields are 16 bits wide (`table_op_callout`).
    let (first, second) = (u16::try_from(first).ok()?, u16::try_from(second).ok()?);
    let request = op.tag()
        | u64::from(first) << REQUEST_IMM_SHIFT
        | u64::from(second) << REQUEST_SECOND_SHIFT;
    let [w0, w1, w2] = op.words(instruction);
    let (a, b, c) = (offset(w0)?, offset(w1)?, offset(w2)?);
    let value = offset(op.value(instruction))?;
    let destination =
        offset((flags & codes::CALLOUT_RESULT != 0).then(|| instruction.register_a()))?;
    let length = u32::try_from(CONTEXT_MEMORY_LENGTH).ok()?;
    let holes = [
        world.table_callout,
        pack(destination, a),
        pack(b, c),
        pack(value, length),
        request,
    ];
    Some(vec![table_callout_row(flags, holes)])
}

/// The row of the table callout with `flags`, with its `holes`.
fn table_callout_row(flags: u32, holes: [u64; 5]) -> Planned {
    let name = leak(codes::wasm_name((
        codes::CALLOUT,
        flags,
        codes::W64,
        codes::REGISTER,
    )));
    Planned {
        stencil: name,
        holes: padded_holes(holes),
        taken: None,
    }
}

/// The b-jit's table rows: each operation's callout row, for the walk `wasm_table_walk` makes.
impl TableSink for Rows<'_, '_> {
    type Out = Option<Vec<Planned>>;

    fn drop_segment(&mut self, _pc: usize, instruction: WideInstruction, op: TableOp) -> Self::Out {
        // The segment a drop names is its environment slot, the immediate.
        callout(self.world, instruction, op, (instruction.imm(), 0), 0)
    }

    fn get(&mut self, pc: usize, instruction: WideInstruction, op: TableOp) -> Self::Out {
        let bound = bindings(self.world, pc)?;
        callout(self.world, instruction, op, bound, codes::CALLOUT_RESULT)
    }

    fn size_or_grow(&mut self, pc: usize, instruction: WideInstruction, op: TableOp) -> Self::Out {
        let bound = bindings(self.world, pc)?;
        // The result is an i32, wrapped as the u-jit's `WrapI64`.
        let flags = codes::CALLOUT_RESULT | codes::CALLOUT_WRAP;
        callout(self.world, instruction, op, bound, flags)
    }

    fn update(&mut self, pc: usize, instruction: WideInstruction, op: TableOp) -> Self::Out {
        let bound = bindings(self.world, pc)?;
        callout(self.world, instruction, op, bound, 0)
    }
}
