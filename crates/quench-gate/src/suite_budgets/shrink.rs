//! The shrink-only debt write of the suite-budgets steps (`QUENCH_DEBT_WRITE=1`): the next debt list from
//! the judged misses.

use super::*;

/// The value a recorded miss moves to on a shrink: the current one only when it is closer to the
/// target than the recorded one, so a worse or equal value keeps the recorded line.
fn tighter(metric: Metric, recorded: f64, current: f64) -> f64 {
    match metric {
        Metric::Score => recorded.max(current),
        Metric::Rss => recorded.min(current),
    }
}

/// The debt list after `QUENCH_DEBT_WRITE=1`, shrink-only. An empty list is seeded with every
/// current miss. Otherwise: a listed miss that now meets its target is removed, a listed miss
/// that is still a miss is tightened (never loosened), a listed miss that could not be judged this
/// sweep is kept, and a miss the list does not hold is not added.
pub(super) fn shrink(before: &Debt, judged: &Judgement) -> Debt {
    if *before == Debt::default() {
        return Debt {
            misses: judged.misses.clone(),
        };
    }
    let mut misses = BTreeMap::new();
    for (key, recorded) in &before.misses {
        match judged.misses.get(key) {
            Some(current) => {
                misses.insert(key.clone(), tighter(key.2, *recorded, *current));
            }
            None if judged.met.contains(key) => {}
            None => {
                misses.insert(key.clone(), *recorded);
            }
        }
    }
    Debt { misses }
}
