//! The adjacent opcode pairs one generated record runs (`FUSED_ROWS`).

use super::*;

macro_rules! define_fused_rows {
    ($((Op::$a:ident as u16, Op::$b:ident as u16, $mode:ident $(,)?)),* $(,)?) => {
        /// The adjacent opcode pairs a tier runs as one generated record (`dispatch_fast::fused_rows`):
        /// row `.0` then row `.1`, with no dispatch between them. Each is a pair of generated rows the
        /// lane meets back to back in loops: a local store or a move then the loop's back jump, a local
        /// read then the test on it. No flagged row (`LaneFields::FLAG_ROLE`) is a member.
        ///
        /// Each entry is `(A, B, MODE)`. `MODE` is one of the `FUSED_*` constants below: a table mode that
        /// `fuse_rows` realizes as the record's settings bits (`MODE_DEAD_FIRST`, `raw_bit(0)`), not as an instance.
        pub const FUSED_ROWS: [(u16, u16, u8); 0usize $(+ { let _ = Op::$a; 1usize })*] = [
            $((Op::$a as u16, Op::$b as u16, $mode)),*
        ];

        /// Expands `$callback!` with every `(a, b, mode)` tuple in `FUSED_ROWS`.
        #[macro_export]
        macro_rules! with_fused_rows {
            ($callback:ident) => {
                $callback!(
                    $((
                        $crate::bytecode::Op::$a as u16,
                        $crate::bytecode::Op::$b as u16,
                        $crate::staged::$mode
                    )),*
                )
            };
        }
    };
}

define_fused_rows![
    // An i32 add of a constant then the direct load at its sum (the load reads the register).
    (
        Op::WasmI32AddImmediate as u16,
        Op::WasmI32Load as u16,
        FUSED_PLAIN,
    ),
    (
        Op::WasmI32AddImmediate as u16,
        Op::WasmI64Load as u16,
        FUSED_PLAIN,
    ),
    (
        Op::WasmI32AddImmediate as u16,
        Op::WasmF32Load as u16,
        FUSED_PLAIN,
    ),
    (
        Op::WasmI32AddImmediate as u16,
        Op::WasmF64Load as u16,
        FUSED_PLAIN,
    ),
    (
        Op::WasmI32AddImmediate as u16,
        Op::WasmI32Load8S as u16,
        FUSED_PLAIN,
    ),
    (
        Op::WasmI32AddImmediate as u16,
        Op::WasmI32Load8U as u16,
        FUSED_PLAIN,
    ),
    (
        Op::WasmI32AddImmediate as u16,
        Op::WasmI32Load16S as u16,
        FUSED_PLAIN,
    ),
    (
        Op::WasmI32AddImmediate as u16,
        Op::WasmI32Load16U as u16,
        FUSED_PLAIN,
    ),
    (
        Op::WasmI32AddImmediate as u16,
        Op::WasmI64Load8S as u16,
        FUSED_PLAIN,
    ),
    (
        Op::WasmI32AddImmediate as u16,
        Op::WasmI64Load8U as u16,
        FUSED_PLAIN,
    ),
    (
        Op::WasmI32AddImmediate as u16,
        Op::WasmI64Load16S as u16,
        FUSED_PLAIN,
    ),
    (
        Op::WasmI32AddImmediate as u16,
        Op::WasmI64Load16U as u16,
        FUSED_PLAIN,
    ),
    (
        Op::WasmI32AddImmediate as u16,
        Op::WasmI64Load32S as u16,
        FUSED_PLAIN,
    ),
    (
        Op::WasmI32AddImmediate as u16,
        Op::WasmI64Load32U as u16,
        FUSED_PLAIN,
    ),
    // Two i32 adds: a strided loop's pointer and counter updates (the second may be the loop's step and test).
    (
        Op::WasmI32Add as u16,
        Op::WasmI32AddImmediateJumpNonZero as u16,
        FUSED_PLAIN,
    ),
    (
        Op::WasmI32Add as u16,
        Op::WasmI32AddImmediate as u16,
        FUSED_PLAIN,
    ),
    (Op::WasmI32Add as u16, Op::WasmI32Add as u16, FUSED_PLAIN),
    (
        Op::WasmI32AddImmediate as u16,
        Op::WasmI32AddImmediateJumpNonZero as u16,
        FUSED_PLAIN,
    ),
    (
        Op::WasmI32AddImmediate as u16,
        Op::WasmI32AddImmediate as u16,
        FUSED_PLAIN,
    ),
    (
        Op::WasmI32AddImmediate as u16,
        Op::WasmI32Add as u16,
        FUSED_PLAIN,
    ),
    // An i32 `and` with an immediate, then the register comparison jump on its result.
    (
        Op::WasmI32AndImmediate as u16,
        Op::WasmJumpI32Equal as u16,
        FUSED_PLAIN,
    ),
    (
        Op::WasmI32AndImmediate as u16,
        Op::WasmJumpI32NotEqual as u16,
        FUSED_PLAIN,
    ),
    // A constant then the direct Wasm store of it (the store reads the constant's register).
    (Op::LoadConst as u16, Op::WasmI32Store as u16, FUSED_PLAIN),
    (Op::LoadConst as u16, Op::WasmI64Store as u16, FUSED_PLAIN),
    (Op::LoadConst as u16, Op::WasmF32Store as u16, FUSED_PLAIN),
    (Op::LoadConst as u16, Op::WasmF64Store as u16, FUSED_PLAIN),
    (Op::LoadConst as u16, Op::WasmI32Store8 as u16, FUSED_PLAIN),
    (Op::LoadConst as u16, Op::WasmI32Store16 as u16, FUSED_PLAIN),
    (Op::LoadConst as u16, Op::WasmI64Store8 as u16, FUSED_PLAIN),
    (Op::LoadConst as u16, Op::WasmI64Store16 as u16, FUSED_PLAIN),
    (Op::LoadConst as u16, Op::WasmI64Store32 as u16, FUSED_PLAIN),
    (Op::StoreLocalPlain as u16, Op::Jump as u16, FUSED_PLAIN),
    (Op::Move as u16, Op::Jump as u16, FUSED_PLAIN),
    // An i32 add of a constant then the unconditional jump after it (a loop latch).
    (Op::WasmI32AddImmediate as u16, Op::Jump as u16, FUSED_PLAIN),
    // A local read then a branch on it.
    (Op::LoadLocalPlain as u16, Op::JumpFalse as u16, FUSED_PLAIN),
    (Op::LoadLocalPlain as u16, Op::JumpTrue as u16, FUSED_PLAIN),
    // `x++` / `x--` on a Number (`ToNumeric` then the update). Subsumes `specialize_updates`
    // (`lane_postfix_update`).
    (Op::ToNumeric as u16, Op::IncDec as u16, FUSED_PLAIN),
    // An update then the unconditional jump after it. Subsumes `specialize_update_jumps`
    // (`lane_inc_dec_jump`) and the update of `specialize_update_back_edges` where it sits
    // directly before the back jump (its loop-test variant `lane_inc_dec_loop` is not kept).
    (Op::IncDec as u16, Op::Jump as u16, FUSED_PLAIN),
    // A Number operation then a branch on its result. Subsumes `specialize_value_jumps`
    // (`lane_value_jump`, the value's write kept: the dead-value variant is not kept).
    (Op::Binary as u16, Op::JumpFalse as u16, FUSED_PLAIN),
    (Op::Binary as u16, Op::JumpTrue as u16, FUSED_PLAIN),
    // Two arithmetic or bitwise operators, the second reading the first's result: `(a + b) * c`,
    // `(a + b) | 0`. Both rows run in full; the first's double result stays raw where the second
    // reads it and nothing after does (`FUSED_RAW`, the hand pair's raw result made general).
    (Op::Binary as u16, Op::Binary as u16, FUSED_RAW),
    // A `typeof` test then the branch on it (`if (typeof x === "number")`).
    (Op::Unary as u16, Op::JumpFalse as u16, FUSED_PLAIN),
    // `!(x instanceof C)` tests also take the `Binary` then `JumpTrue` pair above.
    // `c = c + 1` of a capture: the store, then the read of the same capture. Subsumes
    // `specialize_capture_updates`' store-then-read form (`lane_store_capture_load`).
    (Op::StoreCapture as u16, Op::LoadCapture as u16, FUSED_PLAIN),
    // A bit-field extraction then an i32 operator (another extraction, a multiply, or an xor).
    (
        Op::WasmI32ShiftRightUnsignedAndImmediate as u16,
        Op::WasmI32ShiftRightUnsignedAndImmediate as u16,
        FUSED_PLAIN,
    ),
    (
        Op::WasmI32ShiftRightUnsignedAndImmediate as u16,
        Op::WasmI32Multiply as u16,
        FUSED_PLAIN,
    ),
    (
        Op::WasmI32ShiftRightUnsignedAndImmediate as u16,
        Op::WasmI32XorImmediate as u16,
        FUSED_PLAIN,
    ),
    // A scaled index: a shift left by a constant, then the add that takes it.
    (
        Op::WasmI32ShiftLeftImmediate as u16,
        Op::WasmI32Add as u16,
        FUSED_PLAIN,
    ),
    // A plain i32 store, then a move.
    (Op::WasmI32Store as u16, Op::Move as u16, FUSED_PLAIN),
    (Op::WasmI32Store8 as u16, Op::Move as u16, FUSED_PLAIN),
    (Op::WasmI32Store16 as u16, Op::Move as u16, FUSED_PLAIN),
    // Two moves in a row (a parallel copy resolved in order).
    (Op::Move as u16, Op::Move as u16, FUSED_PLAIN),
    // A move then a Wasm i32 zero test, which reads the register the move wrote.
    (Op::Move as u16, Op::WasmJumpI32Zero as u16, FUSED_PLAIN),
    (Op::Move as u16, Op::WasmJumpI32NonZero as u16, FUSED_PLAIN),
    // A move whose moved value the next i32 load takes as its address.
    (Op::Move as u16, Op::WasmI32Load as u16, FUSED_PLAIN),
    (Op::Move as u16, Op::WasmI32Load8S as u16, FUSED_PLAIN),
    (Op::Move as u16, Op::WasmI32Load8U as u16, FUSED_PLAIN),
    (Op::Move as u16, Op::WasmI32Load16S as u16, FUSED_PLAIN),
    (Op::Move as u16, Op::WasmI32Load16U as u16, FUSED_PLAIN),
    // An i32 load whose value the next branch table selects on (the table reads the register).
    (
        Op::WasmI32Load as u16,
        Op::WasmBranchTable as u16,
        FUSED_PLAIN,
    ),
    (
        Op::WasmI32Load8S as u16,
        Op::WasmBranchTable as u16,
        FUSED_PLAIN,
    ),
    (
        Op::WasmI32Load8U as u16,
        Op::WasmBranchTable as u16,
        FUSED_PLAIN,
    ),
    (
        Op::WasmI32Load16S as u16,
        Op::WasmBranchTable as u16,
        FUSED_PLAIN,
    ),
    (
        Op::WasmI32Load16U as u16,
        Op::WasmBranchTable as u16,
        FUSED_PLAIN,
    ),
    // A local or capture read then a register comparison jump (`JumpBinaryFalse`). Subsumes
    // `specialize_load_branch_pairs` (`load_relation_jump_handler`), both directions of the jump.
    // A comparison jump is not a member: its own row fixes its operator and operand form at its first
    // run (`compare_jump_row`), which a pair's jump decodes at run time, and a pair's jump builds the
    // capture read's whole frame (`row_frame`).
    // A direct load then the direct store of its value, of the same width.
    (Op::WasmI32Load as u16, Op::WasmI32Store as u16, FUSED_PLAIN),
    (
        Op::WasmI32Load8U as u16,
        Op::WasmI32Store8 as u16,
        FUSED_PLAIN,
    ),
    (Op::WasmI64Load as u16, Op::WasmI64Store as u16, FUSED_PLAIN),
    // A pointer chase: an i32 load, then the i32 load its value addresses.
    (Op::WasmI32Load as u16, Op::WasmI32Load as u16, FUSED_PLAIN),
    (
        Op::WasmI32Load as u16,
        Op::WasmI32Load8S as u16,
        FUSED_PLAIN,
    ),
    (
        Op::WasmI32Load as u16,
        Op::WasmI32Load8U as u16,
        FUSED_PLAIN,
    ),
    (
        Op::WasmI32Load as u16,
        Op::WasmI32Load16S as u16,
        FUSED_PLAIN,
    ),
    (
        Op::WasmI32Load as u16,
        Op::WasmI32Load16U as u16,
        FUSED_PLAIN,
    ),
    // An i32 load then the zero test of its value (`WasmJumpI32Zero`, `WasmJumpI32NonZero`).
    (
        Op::WasmI32Load as u16,
        Op::WasmJumpI32Zero as u16,
        FUSED_PLAIN,
    ),
    (
        Op::WasmI32Load as u16,
        Op::WasmJumpI32NonZero as u16,
        FUSED_PLAIN,
    ),
    (
        Op::WasmI32Load8S as u16,
        Op::WasmJumpI32Zero as u16,
        FUSED_PLAIN,
    ),
    (
        Op::WasmI32Load8S as u16,
        Op::WasmJumpI32NonZero as u16,
        FUSED_PLAIN,
    ),
    (
        Op::WasmI32Load8U as u16,
        Op::WasmJumpI32Zero as u16,
        FUSED_PLAIN,
    ),
    (
        Op::WasmI32Load8U as u16,
        Op::WasmJumpI32NonZero as u16,
        FUSED_PLAIN,
    ),
    (
        Op::WasmI32Load16S as u16,
        Op::WasmJumpI32Zero as u16,
        FUSED_PLAIN,
    ),
    (
        Op::WasmI32Load16S as u16,
        Op::WasmJumpI32NonZero as u16,
        FUSED_PLAIN,
    ),
    (
        Op::WasmI32Load16U as u16,
        Op::WasmJumpI32Zero as u16,
        FUSED_PLAIN,
    ),
    (
        Op::WasmI32Load16U as u16,
        Op::WasmJumpI32NonZero as u16,
        FUSED_PLAIN,
    ),
    // `a[++i]`: an update then the keyed read it indexes. Subsumes `specialize_updated_index_reads`
    // (`lane_update_get_index`).
    (Op::IncDec as u16, Op::GetIndex as u16, FUSED_PLAIN),
    // `x[t = i]`: a register copy then the keyed read of the copy's element. Subsumes
    // `specialize_moved_index_reads` (`lane_move_get_index_proved`; the proof is the read's flag).
    (Op::Move as u16, Op::GetIndex as u16, FUSED_PLAIN),
    // `t + K` then the element read or store its result addresses. Subsumes the operator pairs
    // (`specialize_operator_pairs`, `lane_operator_pair` and its constant form) into an element access.
    (Op::Binary as u16, Op::GetIndex as u16, FUSED_PLAIN),
    (Op::Binary as u16, Op::SetIndex as u16, FUSED_PLAIN),
    // `a[i] = v; t = v` of a register copy of the stored value. Subsumes `specialize_store_moves`
    // (`lane_set_index_move`).
    (Op::SetIndex as u16, Op::Move as u16, FUSED_PLAIN),
    // f64 arithmetic then f64 arithmetic (any operator, comparisons included: each row decodes its own
    // operator from its immediate). Subsumes the boxed float pairs (`lane_f64_pair`, `FloatPairs::HANDLERS`).
    (
        Op::WasmF64Binary as u16,
        Op::WasmF64Binary as u16,
        FUSED_PLAIN,
    ),
    // The raw form of the same pair: both rows read and write raw words (`raw_representation`).
    // Subsumes the raw float pairs (`lane_f64_pair` with `RAW`).
    (
        Op::WasmF64BinaryRaw as u16,
        Op::WasmF64BinaryRaw as u16,
        FUSED_PLAIN,
    ),
    // An f64 load then the f64 operator on the loaded value. Subsumes `lane_f64_load_pair`.
    (
        Op::WasmF64Load as u16,
        Op::WasmF64Binary as u16,
        FUSED_PLAIN,
    ),
    // An f64 operator then the f64 store of its result. Subsumes `lane_f64_store_pair`.
    (
        Op::WasmF64Binary as u16,
        Op::WasmF64Store as u16,
        FUSED_PLAIN,
    ),
];
