//! Ordered opcode pairs shared by the runtime, engine and BaseJIT.
fused_pairs!($;
    // An i32 add of a constant then the direct load at its sum (the load reads the register).
    (WasmI32AddImmediate, WasmI32Load),
    (WasmI32AddImmediate, WasmI64Load),
    (WasmI32AddImmediate, WasmF32Load),
    (WasmI32AddImmediate, WasmF64Load),
    (WasmI32AddImmediate, WasmI32Load8S),
    (WasmI32AddImmediate, WasmI32Load8U),
    (WasmI32AddImmediate, WasmI32Load16S),
    (WasmI32AddImmediate, WasmI32Load16U),
    (WasmI32AddImmediate, WasmI64Load8S),
    (WasmI32AddImmediate, WasmI64Load8U),
    (WasmI32AddImmediate, WasmI64Load16S),
    (WasmI32AddImmediate, WasmI64Load16U),
    (WasmI32AddImmediate, WasmI64Load32S),
    (WasmI32AddImmediate, WasmI64Load32U),
    // Two i32 adds: a strided loop's pointer and counter updates (the second may be the loop's step and test).
    (WasmI32Add, WasmI32AddImmediateJumpNonZero),
    (WasmI32Add, WasmI32AddImmediate),
    (WasmI32Add, WasmI32Add),
    (WasmI32AddImmediate, WasmI32AddImmediateJumpNonZero),
    (WasmI32AddImmediate, WasmI32AddImmediate),
    (WasmI32AddImmediate, WasmI32Add),
    // An i32 `and` with an immediate, then the register comparison jump on its result.
    (WasmI32AndImmediate, WasmJumpI32Equal),
    (WasmI32AndImmediate, WasmJumpI32NotEqual),
    // A constant followed by a dense store. The store retains its own miss edge.
    (LoadConst, SetIndex),
    // A constant then the direct Wasm store of it (the store reads the constant's register).
    (LoadConst, WasmI32Store),
    (LoadConst, WasmI64Store),
    (LoadConst, WasmF32Store),
    (LoadConst, WasmF64Store),
    (LoadConst, WasmI32Store8),
    (LoadConst, WasmI32Store16),
    (LoadConst, WasmI64Store8),
    (LoadConst, WasmI64Store16),
    (LoadConst, WasmI64Store32),
    (StoreLocalPlain, Jump),
    (Move, Jump),
    // An i32 add of a constant then the unconditional jump after it (a loop latch).
    (WasmI32AddImmediate, Jump),
    // A local read then a branch on it.
    (LoadLocalPlain, JumpFalse),
    (LoadLocalPlain, JumpTrue),
    // `x++` / `x--` on a Number (`ToNumeric` then the update). Subsumes `specialize_updates`
    // (`lane_postfix_update`).
    (ToNumeric, IncDec),
    // An update then the unconditional jump after it. Subsumes `specialize_update_jumps`
    // (`lane_inc_dec_jump`) and the update of `specialize_update_back_edges` where it sits
    // directly before the back jump (its loop-test variant `lane_inc_dec_loop` is not kept).
    (IncDec, Jump),
    // A Number operation then a branch on its result. Subsumes `specialize_value_jumps`
    // (`lane_value_jump`, the value's write kept: the dead-value variant is not kept).
    (Binary, JumpFalse),
    (Binary, JumpTrue),
    // A Number operation then the comparison jump on its result (`JumpBinaryFalse`, which fuses a comparison
    // and the jump that tests it): the `a + b < c` branch of the b-jit's list (`supernodes.txt`).
    (Binary, JumpBinaryFalse),
    // Two arithmetic or bitwise operators, the second reading the first's result: `(a + b) * c`,
    // `(a + b) | 0`. Both rows run in full; the first's double result stays raw where the second
    // reads it and nothing after does (`FUSED_RAW`, the hand pair's raw result made general).
    (Binary, Binary),
    // A `typeof` test then the branch on it (`if (typeof x === "number")`).
    (Unary, JumpFalse),
    // `!(x instanceof C)` tests also take the `Binary` then `JumpTrue` pair above.
    // `c = c + 1` of a capture: the store, then the read of the same capture. Subsumes
    // `specialize_capture_updates`' store-then-read form (`lane_store_capture_load`).
    (StoreCapture, LoadCapture),
    // A bit-field extraction then an i32 operator (another extraction, a multiply, or an xor).
    (WasmI32ShiftRightUnsignedAndImmediate, WasmI32ShiftRightUnsignedAndImmediate),
    (WasmI32ShiftRightUnsignedAndImmediate, WasmI32Multiply),
    (WasmI32ShiftRightUnsignedAndImmediate, WasmI32XorImmediate),
    // A scaled index: a shift left by a constant, then the add that takes it.
    (WasmI32ShiftLeftImmediate, WasmI32Add),
    // A plain i32 store, then a move.
    (WasmI32Store, Move),
    (WasmI32Store8, Move),
    (WasmI32Store16, Move),
    // Two moves in a row (a parallel copy resolved in order).
    (Move, Move),
    // A move then a Wasm i32 zero test, which reads the register the move wrote.
    (Move, WasmJumpI32Zero),
    (Move, WasmJumpI32NonZero),
    // A move whose moved value the next i32 load takes as its address.
    (Move, WasmI32Load),
    (Move, WasmI32Load8S),
    (Move, WasmI32Load8U),
    (Move, WasmI32Load16S),
    (Move, WasmI32Load16U),
    // An i32 load whose value the next branch table selects on (the table reads the register).
    (WasmI32Load, WasmBranchTable),
    (WasmI32Load8S, WasmBranchTable),
    (WasmI32Load8U, WasmBranchTable),
    (WasmI32Load16S, WasmBranchTable),
    (WasmI32Load16U, WasmBranchTable),
    // A direct load then the direct store of its value, of the same width.
    (WasmI32Load, WasmI32Store),
    (WasmI32Load8U, WasmI32Store8),
    (WasmI64Load, WasmI64Store),
    // A pointer chase: an i32 load, then the i32 load its value addresses.
    (WasmI32Load, WasmI32Load),
    (WasmI32Load, WasmI32Load8S),
    (WasmI32Load, WasmI32Load8U),
    (WasmI32Load, WasmI32Load16S),
    (WasmI32Load, WasmI32Load16U),
    // An i32 load then the zero test of its value (`WasmJumpI32Zero`, `WasmJumpI32NonZero`).
    (WasmI32Load, WasmJumpI32Zero),
    (WasmI32Load, WasmJumpI32NonZero),
    (WasmI32Load8S, WasmJumpI32Zero),
    (WasmI32Load8S, WasmJumpI32NonZero),
    (WasmI32Load8U, WasmJumpI32Zero),
    (WasmI32Load8U, WasmJumpI32NonZero),
    (WasmI32Load16S, WasmJumpI32Zero),
    (WasmI32Load16S, WasmJumpI32NonZero),
    (WasmI32Load16U, WasmJumpI32Zero),
    (WasmI32Load16U, WasmJumpI32NonZero),
    // `a[++i]`: an update then the keyed read it indexes. Subsumes `specialize_updated_index_reads`
    // (`lane_update_get_index`).
    (IncDec, GetIndex),
    // `x[t = i]`: a register copy then the keyed read of the copy's element. Subsumes
    // `specialize_moved_index_reads` (`lane_move_get_index_proved`; the proof is the read's flag).
    (Move, GetIndex),
    // `t + K` then the element read or store its result addresses. Subsumes the operator pairs
    // (`specialize_operator_pairs`, `lane_operator_pair` and its constant form) into an element access.
    (Binary, GetIndex),
    (Binary, SetIndex),
    // An element read then a Number operation on its value (`a + array[i]`), or the comparison jump on it
    // (`array[i] < c`, `JumpBinaryFalse`).
    (GetIndex, Binary),
    (GetIndex, JumpBinaryFalse),
    // `a[i] = v; t = v` of a register copy of the stored value. Subsumes `specialize_store_moves`
    // (`lane_set_index_move`).
    (SetIndex, Move),
    // f64 arithmetic then f64 arithmetic (any operator, comparisons included: each row decodes its own
    // operator from its immediate). Subsumes the boxed float pairs (`lane_f64_pair`, `FloatPairs::HANDLERS`).
    (WasmF64Binary, WasmF64Binary),
    // The raw form of the same pair: both rows read and write raw words (`raw_representation`).
    // Subsumes the raw float pairs (`lane_f64_pair` with `RAW`).
    (WasmF64BinaryRaw, WasmF64BinaryRaw),
    // An f64 load then the f64 operator on the loaded value. Subsumes `lane_f64_load_pair`.
    (WasmF64Load, WasmF64Binary),
    // An f64 operator then the f64 store of its result. Subsumes `lane_f64_store_pair`.
    (WasmF64Binary, WasmF64Store),
    // An indexed value in condition position. The jump row keeps the
    // language's truth test and owns both successors.
    (GetIndex, JumpFalse),
    (GetIndex, JumpTrue),
    // A counted recurrence whose taken edge returns to the update.
    (Binary, CountedLoopStep),
);
