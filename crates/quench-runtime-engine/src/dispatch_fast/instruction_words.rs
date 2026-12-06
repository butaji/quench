//! Instruction words: the record word layout and the back-edge and target-form tables.

use super::*;

/// Whether records may read the accumulator. Without sibling calls every
/// handler returns to the lane loop, which carries no accumulator.
pub(super) const ACCUMULATOR: bool = cfg!(quench_lane_tail_calls);

/// The `FUSED_ROWS` pairs whose second row is `Jump`, by their index in that table: a row followed
/// by a backward jump, which `FUSED_TARGET` may fuse with the target run at the jump's target.
/// `(StoreLocalPlain, Jump)`, `(Move, Jump)` and `(IncDec, Jump)` are the pairs (the check names each one's second row);
/// not `(WasmI32AddImmediate, Jump)`: only a Wasm body has that add, and a target run's rows are JavaScript rows.
pub(super) const BACK_EDGE_PAIRS: [usize; 3] = [31, 32, 37];

const _: () = {
    let mut k = 0;
    while k < BACK_EDGE_PAIRS.len() {
        assert!(
            quench_runtime::staged::FUSED_ROWS[BACK_EDGE_PAIRS[k]].1
                == quench_runtime::staged::JUMP_ROW,
            "a BACK_EDGE_PAIRS entry is not a Jump pair"
        );
        k += 1;
    }
};

/// One `FUSED_TARGET` form of a back edge: whether its target run holds (`holds(target, after)`, where
/// `target` is the target record's handler and `after(k)` the handler of the record `k` places after it,
/// read only by a form with a prefix row), the handler the back edge's record takes for it, and whether
/// that record is the `(IncDec, Jump)` pair's run of the loop's test alone, whose comparison the fusion
/// fixes (`fixed_comparison`).
#[derive(Clone, Copy)]
pub(super) struct TargetForm {
    pub(super) holds: fn(*const (), &dyn Fn(usize) -> *const ()) -> bool,
    pub(super) handler: Handler,
    pub(super) fixes_comparison: bool,
}

/// An environment-window record's immediate: its own (a local slot or closure function, at
/// most `ENVIRONMENT_WINDOW_FIELD`) below, the function's register count above.
pub(super) const ENVIRONMENT_WINDOW_SHIFT: u32 = u16::BITS;

pub(super) const ENVIRONMENT_WINDOW_FIELD: u32 = (1 << ENVIRONMENT_WINDOW_SHIFT) - 1;

/// The `arguments` count row the view gives its kept-arguments fact (`row_near`).
pub(super) const ARGUMENTS_COUNT: u16 = quench_runtime::staged::ARGUMENTS_COUNT_ROW;

/// The jump rows the jump passes fuse and requicken to (`jump_row`).
pub(super) const JUMP: u16 = quench_runtime::staged::JUMP_ROW;

/// The capture rows the capture passes fuse (`specialize_captures`, `specialize_capture_updates`,
/// `specialize_load_branch_pairs`) and whose read a fused update falls back to.
pub(super) const CAPTURE_READ: u16 = quench_runtime::staged::LOAD_CAPTURE_ROW;

pub(super) const CAPTURE_WRITE: u16 = quench_runtime::staged::STORE_CAPTURE_ROW;

// merge: theirs' fused capture update (`specialize_capture_updates`, `lane_update_capture_int32`)
// is not ported: it fuses `lane_operator_int32` and `lane_store_capture_load`, which ours does not
// have. Its records run unfused, with the same semantics.

/// Two inline words cover 128 instruction PCs without a heap allocation;
/// larger functions spill to contiguous words without limiting their size.
pub(super) const INLINE_INSTRUCTION_WORDS: usize = 2;

pub(super) const INSTRUCTION_WORD_BITS: usize = u64::BITS as usize;

pub(super) struct InstructionSet(pub(super) SmallVec<[u64; INLINE_INSTRUCTION_WORDS]>);

impl InstructionSet {
    pub(super) fn new(count: usize) -> Self {
        Self(std::iter::repeat_n(0, count.div_ceil(INSTRUCTION_WORD_BITS)).collect())
    }

    pub(super) fn insert(&mut self, pc: usize) {
        self.0[pc / INSTRUCTION_WORD_BITS] |= 1 << (pc % INSTRUCTION_WORD_BITS);
    }

    pub(super) fn contains(&self, pc: usize) -> bool {
        self.0[pc / INSTRUCTION_WORD_BITS] & (1 << (pc % INSTRUCTION_WORD_BITS)) != 0
    }
}
