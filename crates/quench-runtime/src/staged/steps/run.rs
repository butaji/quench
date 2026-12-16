//! `run_op`: one staged operation run on a stage and its frame through the family dispatch (`step`). The summary
//! instances (`op_summary`) run each opcode's row this way, so an effect or a cost is read from the dispatch the
//! interpreter and the tiers run.
use super::dispatch::step_of;
use super::op_kind::{Any_, KindGroup};
use super::*;

/// The analysis runner has the same domain as `step`. Its operation is
/// supplied dynamically, whereas a lane can inline `step` on a known row.
struct Projection;

impl KindGroup for Projection {
    const MASK: u128 = Any_::MASK;
    const OUTLINE_ARMS: bool = true;
}

/// Runs `operation` on `stage` and `frame`: its word or where control goes.
pub fn run_op<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    operation: Operation<S::Word, S::Proof>,
    stage: &mut S,
    frame: &mut F,
) -> Step<S::Word, F::Control> {
    step_of::<Projection, _, _>(stage, frame, operation)
}
