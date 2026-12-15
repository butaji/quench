//! Check a body's predicted entry savings against the work reached on its own exits.
use crate::compiled::LaneExit;
use crate::compiled::lane_facts::{EntryWork, LoopWork};
use quench_runtime::vm::tier_policy::{EntryTrial, Tiers, body_tier_in_lane};

/// A PC estimates the prefix only on a path without loops. A call into a different
/// activation or a loop may have paid for the entry even when this frame left early.
/// Keep those bodies, and any body with a completion, out of the failed trial.
pub(super) fn observe(tiers: &Tiers, exit: LaneExit, looped: bool) -> EntryTrial {
    let length = match exit {
        LaneExit::Entry => 0,
        LaneExit::At(pc) if !looped => pc,
        _ => return EntryTrial::KEEP,
    };
    let work = EntryWork {
        length,
        calls: false,
        loop_work: LoopWork::None,
    };
    if work.amortizes(tiers, body_tier_in_lane()) {
        EntryTrial::KEEP
    } else {
        EntryTrial::UNPAID
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quench_runtime::vm::tier_policy::STATIC_ROWS;

    #[test]
    fn useful_or_unknown_work_ends_the_trial() {
        for (exit, looped) in [
            (LaneExit::At(0), true),
            (LaneExit::At(1000), false),
            (LaneExit::Callee, false),
            (LaneExit::Inlined { frame: 0, pc: 0 }, false),
        ] {
            assert_eq!(observe(STATIC_ROWS, exit, looped), EntryTrial::KEEP);
        }
    }

    #[test]
    fn only_an_unpaid_prefix_advances_the_trial() {
        for exit in [LaneExit::At(0), LaneExit::At(1), LaneExit::Entry] {
            assert_eq!(observe(STATIC_ROWS, exit, false), EntryTrial::UNPAID);
        }
    }
}
