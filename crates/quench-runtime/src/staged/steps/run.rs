//! `run_op`: one staged operation run on a stage and its frame through the family dispatch (`step`). The summary
//! instances (`op_summary`) run each opcode's row this way, so an effect or a cost is read from the dispatch the
//! interpreter and the tiers run.
use super::dispatch::step;
use super::*;

/// Runs `operation` on `stage` and `frame`: its word or where control goes.
pub fn run_op<S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
    operation: Operation<S::Word, S::Proof>,
    stage: &mut S,
    frame: &mut F,
) -> Step<S::Word, F::Control> {
    step(stage, frame, operation)
}
