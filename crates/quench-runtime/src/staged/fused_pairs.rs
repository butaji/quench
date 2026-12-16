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
