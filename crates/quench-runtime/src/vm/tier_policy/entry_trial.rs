//! A single trial per publication. Observations compose in execution order.
//! A useful or uncertain run ends the trial, so an unlucky suffix cannot restart it.

use super::NATIVE_CREDIT_RUNS;

/// Model a viable body as having conditional probability at least one per
/// native credit period of showing useful work on the next counted entry.
/// Under that assumption P(n misses) <= (1 - 1/period)^n, even for dependent
/// runs. Spend at most 1% per publication, with no repeated looks after a hit.
/// This bounds the decision on observed entries, not the value of a later phase.
const MAX_MISS_PROBABILITY: f64 = 0.01;
const MISS_RATE: f64 = 1.0 - 1.0 / NATIVE_CREDIT_RUNS as f64;
const LIMIT: u16 = {
    assert!(NATIVE_CREDIT_RUNS > 0);
    let mut probability = 1.0;
    let mut count = 0;
    while probability > MAX_MISS_PROBABILITY {
        count += 1;
        probability *= MISS_RATE;
    }
    count
};

/// A segment's initial unpaid entries and whether it encountered a reason to keep
/// the body. Preserve the prefix even for a stopped segment. An earlier segment
/// may take the combined prefix to the decision boundary before that stop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EntryTrial {
    misses: u16,
    stopped: bool,
}

impl EntryTrial {
    pub const EMPTY: Self = Self {
        misses: 0,
        stopped: false,
    };
    pub const UNPAID: Self = Self {
        misses: 1,
        stopped: false,
    };
    pub const KEEP: Self = Self {
        misses: 0,
        stopped: true,
    };

    #[inline]
    pub fn then(self, next: Self) -> Self {
        if self.stopped || self.declines() {
            return self;
        }
        let misses = self.misses.saturating_add(next.misses).min(LIMIT);
        Self {
            misses,
            stopped: misses < LIMIT && next.stopped,
        }
    }

    #[inline]
    pub fn declines(self) -> bool {
        self.misses == LIMIT
    }

    #[inline]
    pub fn stopped(self) -> bool {
        self.stopped
    }

    pub fn entries(self) -> u64 {
        u64::from(self.misses)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn misses(n: u16) -> EntryTrial {
        (0..n).fold(EntryTrial::EMPTY, |a, _| a.then(EntryTrial::UNPAID))
    }

    #[test]
    fn the_first_declining_prefix_meets_the_probability_budget() {
        let n = i32::from(LIMIT);
        assert!(MISS_RATE.powi(n) <= MAX_MISS_PROBABILITY);
        assert!(MISS_RATE.powi(n - 1) > MAX_MISS_PROBABILITY);
        assert!(!misses(LIMIT - 1).declines());
        assert!(misses(LIMIT).declines());
    }

    #[test]
    fn a_later_run_cannot_reverse_either_decision() {
        let edge = misses(LIMIT - 1);
        let saved = edge.then(EntryTrial::KEEP);
        assert!(saved.stopped());
        assert_eq!(saved.then(misses(LIMIT)), saved);
        assert!(
            edge.then(EntryTrial::UNPAID.then(EntryTrial::KEEP))
                .declines()
        );
    }

    #[test]
    fn regrouping_ordered_segments_preserves_the_trial() {
        let cases = [0, 1, LIMIT / 2, LIMIT - 1, LIMIT].map(misses);
        let cases: Vec<_> = cases
            .into_iter()
            .flat_map(|a| [a, a.then(EntryTrial::KEEP)])
            .collect();
        for &a in &cases {
            assert_eq!(a.then(EntryTrial::EMPTY), a);
            assert_eq!(EntryTrial::EMPTY.then(a), a);
            for &b in &cases {
                for &c in &cases {
                    assert_eq!(a.then(b).then(c), a.then(b.then(c)));
                }
            }
        }
    }
}
