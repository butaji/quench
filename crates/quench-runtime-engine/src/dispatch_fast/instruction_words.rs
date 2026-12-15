//! Instruction words: the record word layout and the back-edge and target-form tables.

use super::*;

/// Whether records may read the accumulator. Without sibling calls every
/// handler returns to the lane loop, which carries no accumulator.
pub(super) const ACCUMULATOR: bool = cfg!(quench_lane_tail_calls);

/// An environment-window record's immediate: its own (a local slot or closure function, at
/// most `ENVIRONMENT_WINDOW_FIELD`) below, the function's register count above.
pub(super) const ENVIRONMENT_WINDOW_SHIFT: u32 = u16::BITS;

pub(super) const ENVIRONMENT_WINDOW_FIELD: u32 = (1 << ENVIRONMENT_WINDOW_SHIFT) - 1;

/// The `arguments` count row the view gives its kept-arguments fact (`row_near`).
pub(super) const ARGUMENTS_COUNT: u16 = quench_runtime::bytecode::index::ARGUMENTS_LENGTH;

/// The jump rows the jump passes fuse and requicken to (`jump_row`).
pub(super) const JUMP: u16 = quench_runtime::bytecode::index::JUMP;

/// The capture rows the capture passes fuse (`specialize_captures`, `specialize_capture_updates`,
/// `specialize_load_branch_pairs`) and whose read a fused update falls back to.
pub(super) const CAPTURE_READ: u16 = quench_runtime::bytecode::index::LOAD_CAPTURE;

pub(super) const CAPTURE_WRITE: u16 = quench_runtime::bytecode::index::STORE_CAPTURE;

// merge: theirs' fused capture update (`specialize_capture_updates`, `lane_update_capture_int32`)
// is not ported: it fuses `lane_store_capture_load`, which ours does not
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
