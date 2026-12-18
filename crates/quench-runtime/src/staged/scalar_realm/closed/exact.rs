//! Exact Lua number adapter for the closed scalar executor.

use crate::bytecode::{LoopWindow, Register};
pub(crate) use crate::staged::counted_loop::{
    CountedAddResult, ExactLoopError, ExactLoopPrep, ExactLoopState,
};

#[derive(Clone, Copy)]
pub(crate) struct CountedAddPlan {
    pub(crate) window: LoopWindow,
    pub(crate) visible: Register,
    pub(crate) sum: Register,
    pub(crate) delta: i32,
}

pub(crate) fn add(left: ExactNumber, right: ExactNumber) -> ExactNumber {
    left.add(right)
}
pub(crate) use crate::staged::host_rows::ParsedNumber as ExactNumber;

pub(crate) fn prepare_loop(
    init: ExactNumber,
    limit: ExactNumber,
    step: ExactNumber,
) -> Result<ExactLoopPrep, ExactLoopError> {
    crate::staged::counted_loop::prepare_exact_loop(init, limit, step)
}

pub(crate) fn advance_loop(state: &mut ExactLoopState) -> bool {
    crate::staged::counted_loop::advance_exact_loop(state)
}

pub(crate) fn repeat_counted_add(
    state: ExactLoopState,
    sum: ExactNumber,
    delta: i32,
    fuel: u32,
) -> Option<CountedAddResult> {
    crate::staged::counted_loop::repeat_counted_add(state, sum, delta, fuel)
}
