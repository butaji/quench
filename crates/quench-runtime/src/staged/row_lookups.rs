//! Lookups of an opcode's row: the Wasm, local, window and record constants a tier reads.

use super::*;

/// Whether `op` copies a register (`Move`).
#[inline]
pub const fn copies_register(op: Op) -> bool {
    matches!(op, Op::Move)
}

/// Whether `op` is a Wasm SIMD operator (`WasmSimd`) on the lane's vector registers.
#[inline]
pub const fn wasm_simd(op: Op) -> bool {
    matches!(op, Op::WasmSimd)
}

/// Whether `op` is a Wasm `i8x16.shuffle` (`WasmSimdShuffle`), whose lane indices are its constant.
#[inline]
pub const fn wasm_simd_shuffle(op: Op) -> bool {
    matches!(op, Op::WasmSimdShuffle)
}

/// Whether `op` is a Wasm effective address (`WasmMemoryAddress`) of the function's memory.
#[inline]
pub const fn wasm_memory_address(op: Op) -> bool {
    matches!(op, Op::WasmMemoryAddress)
}

/// Whether `op` is a generic Wasm memory load (`WasmMemoryLoad`) of the function's memory.
#[inline]
pub const fn wasm_memory_load(op: Op) -> bool {
    matches!(op, Op::WasmMemoryLoad)
}

/// Whether `op` is a generic Wasm memory store (`WasmMemoryStore`) of the function's memory.
#[inline]
pub const fn wasm_memory_store(op: Op) -> bool {
    matches!(op, Op::WasmMemoryStore)
}

/// The opcodes of the Wasm i32 zero tests, which the lane names to give a zero test's row the
/// handler of its direction (`jump_row`).
pub const WASM_I32_ADD_IMMEDIATE_ROW: u16 = Op::WasmI32AddImmediate as u16;
/// The opcodes of the by-name load rows, one per `NameLoad`, which a tier names to instantiate
/// the row of a binding it resolved (`lane_frame::name_row`).
pub const LOAD_NAME_ROW: u16 = Op::LoadName as u16;
pub const LOAD_NAME_CALL_ROW: u16 = Op::LoadNameCall as u16;
pub const LOAD_NAME_TYPEOF_ROW: u16 = Op::LoadNameTypeof as u16;
/// The opcodes whose rows are the checked local accesses (`checked_local`), which a window's
/// specialization recognizes by their row.
pub const LOCAL_LOAD_ROW: u16 = Op::LoadLocal as u16;
pub const LOCAL_STORE_ROW: u16 = Op::StoreLocal as u16;
pub const LOCAL_INITIALIZE_ROW: u16 = Op::InitializeTdz as u16;
pub const LOAD_LOCAL_PLAIN_ROW: u16 = Op::LoadLocalPlain as u16;
/// The opcodes whose rows read and write the running captured environment's slots (`LoadEnvLocal`,
/// `StoreEnvLocal`), which a frame's specialization rewrites where the slot is not captured.
pub const LOAD_ENV_LOCAL_ROW: u16 = Op::LoadEnvLocal as u16;

/// The local slot a local-access record names. An environment window's record carries its register
/// count above the slot (`dispatch_fast::specialize_environment_window`), so the slot is the low half
/// of its immediate; every local decoder reads it through here.
#[inline]
pub const fn window_slot(imm: u32) -> u16 {
    (imm & u16::MAX as u32) as u16
}

/// The register base of the environment window a local-access record names, where its immediate
/// carries one (`window_slot` names the slot above it); `0` where none is named.
#[inline]
pub const fn window_base(imm: u32) -> u16 {
    (imm >> u16::BITS) as u16
}

/// The row that runs a window's local access `op` (a load, store or initialization of a frame local
/// or an environment slot), or `None` where `op` is no local access.
// HAND-WRITTEN [dispatches per opcode or row]
// Why: maps load, store and init opcodes to their local row constants by hand, a per-opcode choice the row should make.
// Delete by: a local access field on the staged row (staged/operation.rs) should answer this, so no opcode list lives here.
pub const fn local_access_row(op: Op) -> Option<u16> {
    match op {
        Op::LoadLocal | Op::LoadEnvLocal => Some(LOCAL_LOAD_ROW),
        Op::LoadLocalPlain => Some(LOAD_LOCAL_PLAIN_ROW),
        Op::StoreLocal | Op::StoreEnvLocal => Some(LOCAL_STORE_ROW),
        Op::StoreLocalPlain => Some(STORE_LOCAL_PLAIN_ROW),
        Op::InitializeTdz => Some(LOCAL_INITIALIZE_ROW),
        _ => None,
    }
}

/// Whether `op` is a checked local access: its row reads and writes the frame's own locals in
/// place, and leaves to the general step (`Miss::General`) for any slot those locals do not hold.
#[inline]
pub const fn checked_local(op: Op) -> bool {
    op.traits().has(Traits::CHECKED_LOCAL)
}

/// Whether `op`'s row writes its result register itself when it answers a value. A keyed for-in
/// read (`EnumeratedGet`) answers the word it read and leaves the write to the tier; a global
/// store has no result register, and answers the source word it stored; a store's result is its
/// `b` register and an InitializeTdz has none.
pub const fn row_writes_result(op: Op) -> bool {
    // A Wasm row writes the result register its record names, if any. A store, a global store and
    // a fill name none: the lane must not write the answered word into their record's `a`, which
    // a fill leaves at register 0 (`wasm_emit`'s fill emission).
    if matches!(op.staged(), Some(Decoder::WasmState | Decoder::WasmMemory)) {
        return true;
    }
    // An opcode whose A field is no result register defines none, so there is nothing for the lane
    // to write: its row's value (a cleanup pop's 0, a store's source) must not land in register A.
    if !matches!(
        op.field_layout(crate::bytecode::InstructionField::A),
        crate::bytecode::FieldLayout::ResultRegister
    ) {
        return true;
    }
    // A keyed read's answer is written by the lane (its record's result register, as every
    // producer writes it beside the carried value).
    !op.traits().has(Traits::LANE_WRITES_RESULT)
}

/// The truthiness on which `op` jumps, for a jump on its register's truthiness
/// (`Operation::JumpIf`'s `taken`).
// HAND-WRITTEN [dispatches per opcode or row]
// Why: reads the truthiness an opcode jumps on from the opcode itself, not from the staged jump row.
// Delete by: the staged jump row should carry its taken truthiness (Operation JumpIf taken), decoded from the instruction.
#[inline]
pub const fn truth_jump(op: Op) -> Option<bool> {
    match op {
        Op::JumpFalse => Some(false),
        Op::JumpTrue => Some(true),
        _ => None,
    }
}

/// The `Op` of the `*_ROW` constant `row`, the bridge from a row constant to the opcode a record is
/// built with (`WideInstruction::new`). Panics on a constant no opcode carries.
#[inline]
pub const fn row_op(row: u16) -> Op {
    match Op::from_index(row as usize) {
        Some(op) => op,
        None => panic!("a staged row constant names no opcode"),
    }
}

/// The `*_ROW` constants of the records a tier builds: a call, a move, a named field read and its
/// stores. `row_op` gives the record's `Op`.
pub(crate) const CALL_ROW: u16 = Op::Call as u16;
pub const MOVE_ROW: u16 = Op::Move as u16;
pub const GET_FIELD_ROW: u16 = Op::GetField as u16;
pub(crate) const SET_FIELD_ROW: u16 = Op::SetField as u16;
pub(crate) const SET_THIS_FIELD_ROW: u16 = Op::SetThisField as u16;
