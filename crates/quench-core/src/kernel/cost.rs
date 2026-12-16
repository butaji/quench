//! The one cost rule. Every block has one ledger; it decides the block's depth with back
//! pressure: at each doubling of the block's runs it weighs what the next depth would save
//! over as many runs again (the Lindy prediction) against what building it costs, plus the
//! memory it keeps and the recoveries the block has needed. It stops weighing once it settles.

use crate::kernel::print::Cost;

/// Ir charged per byte of code kept resident (memory is priced in the same unit as time).
pub const IR_PER_RESIDENT_BYTE: u64 = 1;
/// Ir one recovery costs: a deeper code leaving into the base at a resume point.
pub const RECOVERY_IR: u64 = 64;
/// Runs before the first weighing: a block that ran once has no prediction yet.
pub const FIRST_WEIGH: u64 = 2;
/// Weighings before a block stops being weighed.
const NEVER: u64 = u64::MAX;

/// What the ledger decided at a weighing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    /// Build the next depth now.
    Deepen,
    /// Not yet: weigh again at the next doubling.
    Wait,
    /// Stop weighing: this depth is final until a dependency retires it.
    Settle,
}

/// One block's cost ledger.
#[derive(Clone, Debug)]
pub struct Ledger {
    /// The run count at which the entry cell calls back to weigh.
    weigh_at: u64,
}

impl Default for Ledger {
    fn default() -> Self {
        Self { weigh_at: FIRST_WEIGH }
    }
}

impl Ledger {
    /// The run count the entry cell compares against.
    pub const fn weigh_at(&self) -> u64 {
        self.weigh_at
    }

    /// Weighs a block that has run `runs` times at a depth costing `now`, against the next
    /// depth's estimate (`None` when there is no deeper depth or it refuses the block).
    /// `recoveries` is the count of recoveries into the base since the last weighing.
    pub fn weigh(&mut self, runs: u64, now: &Cost, next: Option<&Cost>, recoveries: u32) -> Decision {
        let Some(next) = next else { return self.settle() };
        let recovery = u64::from(recoveries) * RECOVERY_IR;
        let saved = now.per_run.saturating_sub(next.per_run) * runs;
        let price = next.build + next.bytes * IR_PER_RESIDENT_BYTE + recovery;
        if saved > price {
            self.weigh_at = runs.saturating_mul(2);
            return Decision::Deepen;
        }
        if now.per_run <= next.per_run {
            return self.settle();
        }
        self.weigh_at = runs.saturating_mul(2);
        Decision::Wait
    }

    /// A dependency retired this block's deeper code: start weighing again from here.
    pub fn rearm(&mut self, runs: u64) {
        self.weigh_at = runs.saturating_mul(2).max(FIRST_WEIGH);
    }

    fn settle(&mut self) -> Decision {
        self.weigh_at = NEVER;
        Decision::Settle
    }
}
