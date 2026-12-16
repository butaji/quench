//! The adjacent opcode pairs one generated record runs (`FUSED_ROWS`).

use super::*;

use crate::bytecode::{ControlFlowLayout, InstructionField};

/// Invokes `$callback!` with every fused pair `(Op_A, Op_B)` in index order (`FUSED_ROWS`).
/// Both `FUSED_ROWS` and `dispatch_fast`'s install table expand from this single list.
#[macro_export]
macro_rules! with_fused_rows {
    ($callback:ident) => {
        $callback!(
            // An i32 add of a constant then the direct load at its sum (the load reads the register).
            ($crate::bytecode::Op::WasmI32AddImmediate, $crate::bytecode::Op::WasmI32Load),
            ($crate::bytecode::Op::WasmI32AddImmediate, $crate::bytecode::Op::WasmI64Load),
            ($crate::bytecode::Op::WasmI32AddImmediate, $crate::bytecode::Op::WasmF32Load),
            ($crate::bytecode::Op::WasmI32AddImmediate, $crate::bytecode::Op::WasmF64Load),
            ($crate::bytecode::Op::WasmI32AddImmediate, $crate::bytecode::Op::WasmI32Load8S),
            ($crate::bytecode::Op::WasmI32AddImmediate, $crate::bytecode::Op::WasmI32Load8U),
            ($crate::bytecode::Op::WasmI32AddImmediate, $crate::bytecode::Op::WasmI32Load16S),
            ($crate::bytecode::Op::WasmI32AddImmediate, $crate::bytecode::Op::WasmI32Load16U),
            ($crate::bytecode::Op::WasmI32AddImmediate, $crate::bytecode::Op::WasmI64Load8S),
            ($crate::bytecode::Op::WasmI32AddImmediate, $crate::bytecode::Op::WasmI64Load8U),
            ($crate::bytecode::Op::WasmI32AddImmediate, $crate::bytecode::Op::WasmI64Load16S),
            ($crate::bytecode::Op::WasmI32AddImmediate, $crate::bytecode::Op::WasmI64Load16U),
            ($crate::bytecode::Op::WasmI32AddImmediate, $crate::bytecode::Op::WasmI64Load32S),
            ($crate::bytecode::Op::WasmI32AddImmediate, $crate::bytecode::Op::WasmI64Load32U),
            // Two i32 adds: a strided loop's pointer and counter updates (the second may be the loop's step and test).
            ($crate::bytecode::Op::WasmI32Add, $crate::bytecode::Op::WasmI32AddImmediateJumpNonZero),
            ($crate::bytecode::Op::WasmI32Add, $crate::bytecode::Op::WasmI32AddImmediate),
            ($crate::bytecode::Op::WasmI32Add, $crate::bytecode::Op::WasmI32Add),
            ($crate::bytecode::Op::WasmI32AddImmediate, $crate::bytecode::Op::WasmI32AddImmediateJumpNonZero),
            ($crate::bytecode::Op::WasmI32AddImmediate, $crate::bytecode::Op::WasmI32AddImmediate),
            ($crate::bytecode::Op::WasmI32AddImmediate, $crate::bytecode::Op::WasmI32Add),
            // An i32 `and` with an immediate, then the register comparison jump on its result.
            ($crate::bytecode::Op::WasmI32AndImmediate, $crate::bytecode::Op::WasmJumpI32Equal),
            ($crate::bytecode::Op::WasmI32AndImmediate, $crate::bytecode::Op::WasmJumpI32NotEqual),
            // A constant followed by a dense store. The store retains its own miss edge.
            ($crate::bytecode::Op::LoadConst, $crate::bytecode::Op::SetIndex),
            // A constant then the direct Wasm store of it (the store reads the constant's register).
            ($crate::bytecode::Op::LoadConst, $crate::bytecode::Op::WasmI32Store),
            ($crate::bytecode::Op::LoadConst, $crate::bytecode::Op::WasmI64Store),
            ($crate::bytecode::Op::LoadConst, $crate::bytecode::Op::WasmF32Store),
            ($crate::bytecode::Op::LoadConst, $crate::bytecode::Op::WasmF64Store),
            ($crate::bytecode::Op::LoadConst, $crate::bytecode::Op::WasmI32Store8),
            ($crate::bytecode::Op::LoadConst, $crate::bytecode::Op::WasmI32Store16),
            ($crate::bytecode::Op::LoadConst, $crate::bytecode::Op::WasmI64Store8),
            ($crate::bytecode::Op::LoadConst, $crate::bytecode::Op::WasmI64Store16),
            ($crate::bytecode::Op::LoadConst, $crate::bytecode::Op::WasmI64Store32),
            ($crate::bytecode::Op::StoreLocalPlain, $crate::bytecode::Op::Jump),
            ($crate::bytecode::Op::Move, $crate::bytecode::Op::Jump),
            // An i32 add of a constant then the unconditional jump after it (a loop latch).
            ($crate::bytecode::Op::WasmI32AddImmediate, $crate::bytecode::Op::Jump),
            // A local read then a branch on it.
            ($crate::bytecode::Op::LoadLocalPlain, $crate::bytecode::Op::JumpFalse),
            ($crate::bytecode::Op::LoadLocalPlain, $crate::bytecode::Op::JumpTrue),
            // `x++` / `x--` on a Number (`ToNumeric` then the update). Subsumes `specialize_updates`
            // (`lane_postfix_update`).
            ($crate::bytecode::Op::ToNumeric, $crate::bytecode::Op::IncDec),
            // An update then the unconditional jump after it. Subsumes `specialize_update_jumps`
            // (`lane_inc_dec_jump`) and the update of `specialize_update_back_edges` where it sits
            // directly before the back jump (its loop-test variant `lane_inc_dec_loop` is not kept).
            ($crate::bytecode::Op::IncDec, $crate::bytecode::Op::Jump),
            // A Number operation then a branch on its result. Subsumes `specialize_value_jumps`
            // (`lane_value_jump`, the value's write kept: the dead-value variant is not kept).
            ($crate::bytecode::Op::Binary, $crate::bytecode::Op::JumpFalse),
            ($crate::bytecode::Op::Binary, $crate::bytecode::Op::JumpTrue),
            // A Number operation then the comparison jump on its result (`JumpBinaryFalse`, which fuses a comparison
            // and the jump that tests it): the `a + b < c` branch of the b-jit's list (`supernodes.txt`).
            ($crate::bytecode::Op::Binary, $crate::bytecode::Op::JumpBinaryFalse),
            // Two arithmetic or bitwise operators, the second reading the first's result: `(a + b) * c`,
            // `(a + b) | 0`. Both rows run in full; the first's double result stays raw where the second
            // reads it and nothing after does (`FUSED_RAW`, the hand pair's raw result made general).
            ($crate::bytecode::Op::Binary, $crate::bytecode::Op::Binary),
            // A `typeof` test then the branch on it (`if (typeof x === "number")`).
            ($crate::bytecode::Op::Unary, $crate::bytecode::Op::JumpFalse),
            // `!(x instanceof C)` tests also take the `Binary` then `JumpTrue` pair above.
            // `c = c + 1` of a capture: the store, then the read of the same capture. Subsumes
            // `specialize_capture_updates`' store-then-read form (`lane_store_capture_load`).
            ($crate::bytecode::Op::StoreCapture, $crate::bytecode::Op::LoadCapture),
            // A bit-field extraction then an i32 operator (another extraction, a multiply, or an xor).
            ($crate::bytecode::Op::WasmI32ShiftRightUnsignedAndImmediate, $crate::bytecode::Op::WasmI32ShiftRightUnsignedAndImmediate),
            ($crate::bytecode::Op::WasmI32ShiftRightUnsignedAndImmediate, $crate::bytecode::Op::WasmI32Multiply),
            ($crate::bytecode::Op::WasmI32ShiftRightUnsignedAndImmediate, $crate::bytecode::Op::WasmI32XorImmediate),
            // A scaled index: a shift left by a constant, then the add that takes it.
            ($crate::bytecode::Op::WasmI32ShiftLeftImmediate, $crate::bytecode::Op::WasmI32Add),
            // A plain i32 store, then a move.
            ($crate::bytecode::Op::WasmI32Store, $crate::bytecode::Op::Move),
            ($crate::bytecode::Op::WasmI32Store8, $crate::bytecode::Op::Move),
            ($crate::bytecode::Op::WasmI32Store16, $crate::bytecode::Op::Move),
            // Two moves in a row (a parallel copy resolved in order).
            ($crate::bytecode::Op::Move, $crate::bytecode::Op::Move),
            // A move then a Wasm i32 zero test, which reads the register the move wrote.
            ($crate::bytecode::Op::Move, $crate::bytecode::Op::WasmJumpI32Zero),
            ($crate::bytecode::Op::Move, $crate::bytecode::Op::WasmJumpI32NonZero),
            // A move whose moved value the next i32 load takes as its address.
            ($crate::bytecode::Op::Move, $crate::bytecode::Op::WasmI32Load),
            ($crate::bytecode::Op::Move, $crate::bytecode::Op::WasmI32Load8S),
            ($crate::bytecode::Op::Move, $crate::bytecode::Op::WasmI32Load8U),
            ($crate::bytecode::Op::Move, $crate::bytecode::Op::WasmI32Load16S),
            ($crate::bytecode::Op::Move, $crate::bytecode::Op::WasmI32Load16U),
            // An i32 load whose value the next branch table selects on (the table reads the register).
            ($crate::bytecode::Op::WasmI32Load, $crate::bytecode::Op::WasmBranchTable),
            ($crate::bytecode::Op::WasmI32Load8S, $crate::bytecode::Op::WasmBranchTable),
            ($crate::bytecode::Op::WasmI32Load8U, $crate::bytecode::Op::WasmBranchTable),
            ($crate::bytecode::Op::WasmI32Load16S, $crate::bytecode::Op::WasmBranchTable),
            ($crate::bytecode::Op::WasmI32Load16U, $crate::bytecode::Op::WasmBranchTable),
            // A direct load then the direct store of its value, of the same width.
            ($crate::bytecode::Op::WasmI32Load, $crate::bytecode::Op::WasmI32Store),
            ($crate::bytecode::Op::WasmI32Load8U, $crate::bytecode::Op::WasmI32Store8),
            ($crate::bytecode::Op::WasmI64Load, $crate::bytecode::Op::WasmI64Store),
            // A pointer chase: an i32 load, then the i32 load its value addresses.
            ($crate::bytecode::Op::WasmI32Load, $crate::bytecode::Op::WasmI32Load),
            ($crate::bytecode::Op::WasmI32Load, $crate::bytecode::Op::WasmI32Load8S),
            ($crate::bytecode::Op::WasmI32Load, $crate::bytecode::Op::WasmI32Load8U),
            ($crate::bytecode::Op::WasmI32Load, $crate::bytecode::Op::WasmI32Load16S),
            ($crate::bytecode::Op::WasmI32Load, $crate::bytecode::Op::WasmI32Load16U),
            // An i32 load then the zero test of its value (`WasmJumpI32Zero`, `WasmJumpI32NonZero`).
            ($crate::bytecode::Op::WasmI32Load, $crate::bytecode::Op::WasmJumpI32Zero),
            ($crate::bytecode::Op::WasmI32Load, $crate::bytecode::Op::WasmJumpI32NonZero),
            ($crate::bytecode::Op::WasmI32Load8S, $crate::bytecode::Op::WasmJumpI32Zero),
            ($crate::bytecode::Op::WasmI32Load8S, $crate::bytecode::Op::WasmJumpI32NonZero),
            ($crate::bytecode::Op::WasmI32Load8U, $crate::bytecode::Op::WasmJumpI32Zero),
            ($crate::bytecode::Op::WasmI32Load8U, $crate::bytecode::Op::WasmJumpI32NonZero),
            ($crate::bytecode::Op::WasmI32Load16S, $crate::bytecode::Op::WasmJumpI32Zero),
            ($crate::bytecode::Op::WasmI32Load16S, $crate::bytecode::Op::WasmJumpI32NonZero),
            ($crate::bytecode::Op::WasmI32Load16U, $crate::bytecode::Op::WasmJumpI32Zero),
            ($crate::bytecode::Op::WasmI32Load16U, $crate::bytecode::Op::WasmJumpI32NonZero),
            // `a[++i]`: an update then the keyed read it indexes. Subsumes `specialize_updated_index_reads`
            // (`lane_update_get_index`).
            ($crate::bytecode::Op::IncDec, $crate::bytecode::Op::GetIndex),
            // `x[t = i]`: a register copy then the keyed read of the copy's element. Subsumes
            // `specialize_moved_index_reads` (`lane_move_get_index_proved`; the proof is the read's flag).
            ($crate::bytecode::Op::Move, $crate::bytecode::Op::GetIndex),
            // `t + K` then the element read or store its result addresses. Subsumes the operator pairs
            // (`specialize_operator_pairs`, `lane_operator_pair` and its constant form) into an element access.
            ($crate::bytecode::Op::Binary, $crate::bytecode::Op::GetIndex),
            ($crate::bytecode::Op::Binary, $crate::bytecode::Op::SetIndex),
            // An element read then a Number operation on its value (`a + array[i]`), or the comparison jump on it
            // (`array[i] < c`, `JumpBinaryFalse`).
            ($crate::bytecode::Op::GetIndex, $crate::bytecode::Op::Binary),
            ($crate::bytecode::Op::GetIndex, $crate::bytecode::Op::JumpBinaryFalse),
            // `a[i] = v; t = v` of a register copy of the stored value. Subsumes `specialize_store_moves`
            // (`lane_set_index_move`).
            ($crate::bytecode::Op::SetIndex, $crate::bytecode::Op::Move),
            // f64 arithmetic then f64 arithmetic (any operator, comparisons included: each row decodes its own
            // operator from its immediate). Subsumes the boxed float pairs (`lane_f64_pair`, `FloatPairs::HANDLERS`).
            ($crate::bytecode::Op::WasmF64Binary, $crate::bytecode::Op::WasmF64Binary),
            // The raw form of the same pair: both rows read and write raw words (`raw_representation`).
            // Subsumes the raw float pairs (`lane_f64_pair` with `RAW`).
            ($crate::bytecode::Op::WasmF64BinaryRaw, $crate::bytecode::Op::WasmF64BinaryRaw),
            // An f64 load then the f64 operator on the loaded value. Subsumes `lane_f64_load_pair`.
            ($crate::bytecode::Op::WasmF64Load, $crate::bytecode::Op::WasmF64Binary),
            // An f64 operator then the f64 store of its result. Subsumes `lane_f64_store_pair`.
            ($crate::bytecode::Op::WasmF64Binary, $crate::bytecode::Op::WasmF64Store),
            // An indexed value in condition position. The jump row keeps the
            // language's truth test and owns both successors.
            ($crate::bytecode::Op::GetIndex, $crate::bytecode::Op::JumpFalse),
            ($crate::bytecode::Op::GetIndex, $crate::bytecode::Op::JumpTrue),
            // A counted recurrence whose taken edge returns to the update.
            ($crate::bytecode::Op::Binary, $crate::bytecode::Op::CountedLoopStep),
        )
    };
}

macro_rules! count_fused_rows {
    ($(($a:path, $b:path)),* $(,)?) => { [$(stringify!($a)),*].len() };
}

macro_rules! build_fused_rows {
    ($(($a:path, $b:path)),* $(,)?) => { [$(($a as u16, $b as u16, fusion_family($a, $b))),*] };
}

const FUSED_ROW_COUNT: usize = with_fused_rows!(count_fused_rows);

/// Whether a fused pair or chain whose head row is `head` is a window one: `head` is a local access row
/// (`local_access_row`, the rows a window's local takes its window row for).
pub const fn window_head(head: Op) -> bool {
    local_access_row(head).is_some()
}

/// The family of the pair `a`, `b`, derived from the rows' facts (`FUSED_ROWS`' family column):
/// `FUSED_WINDOW` where `window_head(a)`, `FUSED_RAW` where both rows are Number operators (`keeps_raw_number`),
/// else `FUSED_PLAIN`.
pub const fn fusion_family(a: Op, b: Op) -> u8 {
    if window_head(a) {
        FUSED_WINDOW
    } else if a.keeps_raw_number() && b.keeps_raw_number() {
        FUSED_RAW
    } else {
        FUSED_PLAIN
    }
}

/// The family of a pair's plain table record: a window pair's plain record is `FUSED_PLAIN`, as the table installs
/// the plain rows and the window pairs' table installs the window rows (`FUSED_WINDOW`).
pub const fn table_family(family: u8) -> u8 {
    if family == FUSED_WINDOW {
        FUSED_PLAIN
    } else {
        family
    }
}

/// How many `FUSED_ROWS` entries have family `family`.
pub const fn family_count(family: u8) -> usize {
    let mut count = 0;
    let mut pair = 0;
    while pair < FUSED_ROW_COUNT {
        if FUSED_ROWS[pair].2 == family {
            count += 1;
        }
        pair += 1;
    }
    count
}

/// The `FUSED_ROWS` indices of the entries with family `family`, in table order (`N` is `family_count`).
pub const fn family_indices<const N: usize>(family: u8) -> [usize; N] {
    let mut indices = [0; N];
    let mut pair = 0;
    let mut found = 0;
    while pair < FUSED_ROW_COUNT {
        if FUSED_ROWS[pair].2 == family {
            indices[found] = pair;
            found += 1;
        }
        pair += 1;
    }
    indices
}

/// Whether `op` is a move or a pure load: a register copy, a constant, a plain local, a capture or a Wasm memory load.
const fn is_move_or_load(op: Op) -> bool {
    op.copies_register()
        || op.traits().has(Traits::CONSTANT_LOAD)
        || op.traits().has(Traits::PLAIN_LOCAL_LOAD)
        || op.traits().has(Traits::CAPTURE_LOAD)
        || wasm_memory_load(op)
}

/// Whether the field `field` of `op` is a register or an operand (which may name one).
const fn reads_field(op: Op, field: InstructionField) -> bool {
    let layout = op.field_layout(field);
    layout.reads_register() || layout.is_operand_field()
}

/// Whether `op` may read a register: one of its three fields is a register or an operand.
const fn reads_a_register(op: Op) -> bool {
    reads_field(op, InstructionField::A)
        || reads_field(op, InstructionField::B)
        || reads_field(op, InstructionField::C)
}

/// Whether `op` is a jump or a branch by its row (`ControlFlowLayout`).
const fn jumps_or_branches(op: Op) -> bool {
    matches!(
        op.control_flow_layout(),
        ControlFlowLayout::Jump
            | ControlFlowLayout::ConditionalJump
            | ControlFlowLayout::BranchTable
    )
}

/// Whether the pair `a`, `b` is admissible by row facts: `b` reads a register `a` writes (`has_result_register`),
/// `b` is a jump or a branch, both are moves or pure loads, or `a` writes no register (a store) and `b` is a move or a
/// pure load, whose register effects `a` cannot disturb.
pub const fn fusion_rule(a: Op, b: Op) -> bool {
    (a.has_result_register() && reads_a_register(b))
        || jumps_or_branches(b)
        || (is_move_or_load(a) && is_move_or_load(b))
        || (!a.has_result_register() && is_move_or_load(b))
}

/// Whether every `FUSED_ROWS` entry is admitted by `fusion_rule`.
const fn every_pair_admitted() -> bool {
    let mut pair = 0;
    while pair < FUSED_ROW_COUNT {
        let (a, b, _) = FUSED_ROWS[pair];
        let (first, second) = (row_op(a), row_op(b));
        if !fusion_rule(first, second) {
            return false;
        }
        pair += 1;
    }
    true
}

const _: () = assert!(every_pair_admitted(), "a FUSED_ROWS pair fails fusion_rule");

/// The adjacent opcode pairs a tier runs as one generated record (`dispatch_fast::fused_rows`):
/// row `.0` then row `.1`, with no dispatch between them. Each is a pair of generated rows the
/// lane meets back to back in loops: a local store or a move then the loop's back jump, a local
/// read then the test on it. No flagged row (`LaneFields::FLAG_ROLE`) is a member.
///
/// Each entry is `(A, B, FAMILY)` with `FAMILY = fusion_family(A, B)`, one of the `FUSED_*` constants below. A
/// family is a table mode that `fuse_rows` realizes as the record's settings bits (`MODE_DEAD_FIRST`, `raw_bit(0)`),
/// not as an instance.
pub const FUSED_ROWS: [(u16, u16, u8); FUSED_ROW_COUNT] = with_fused_rows!(build_fused_rows);
