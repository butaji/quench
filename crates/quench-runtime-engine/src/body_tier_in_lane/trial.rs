//! Check a body's predicted entry savings against the work reached on its own exits.
use crate::compiled::LaneExit;
use crate::compiled::lane_facts::{EntryWork, LoopWork};
use quench_runtime::vm::tier_policy::{Tiers, body_tier_in_lane};

/// A PC estimates the prefix only on a path without loops. A call into a different
/// activation or a loop may have paid for the entry even when this frame left early.
/// Keep those bodies, and any body with a completion, out of the failed trial.
pub(super) fn unpaid_prefix(
    tiers: &Tiers,
    exit: LaneExit,
    looped: bool,
    (completions, streak): (u64, u64),
) -> Option<u64> {
    if completions != 0 || tiers.admits_all {
        return None;
    }
    let length = match exit {
        LaneExit::Entry => 0,
        LaneExit::At(pc) if !looped => pc,
        _ => return Some(0),
    };
    let work = EntryWork {
        length,
        calls: false,
        loop_work: LoopWork::None,
    };
    Some(if work.amortizes(tiers, body_tier_in_lane()) {
        0
    } else {
        streak + 1
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use quench_runtime::vm::tier_policy::STATIC_ROWS;

    #[test]
    fn a_completed_or_natively_credited_body_keeps_its_evidence() {
        assert_eq!(
            unpaid_prefix(STATIC_ROWS, LaneExit::At(0), false, (1, 0)),
            None
        );
    }

    #[test]
    fn useful_or_unknown_work_breaks_the_streak() {
        for (exit, looped) in [
            (LaneExit::At(0), true),
            (LaneExit::At(1000), false),
            (LaneExit::Callee, false),
            (LaneExit::Inlined { frame: 0, pc: 0 }, false),
        ] {
            assert_eq!(unpaid_prefix(STATIC_ROWS, exit, looped, (0, 7)), Some(0));
        }
    }

    #[test]
    fn only_an_unpaid_prefix_advances_the_trial() {
        for exit in [LaneExit::At(0), LaneExit::At(1), LaneExit::Entry] {
            assert_eq!(unpaid_prefix(STATIC_ROWS, exit, false, (0, 7)), Some(8));
        }
    }
}
