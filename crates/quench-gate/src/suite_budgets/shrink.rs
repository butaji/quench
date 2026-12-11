//! The shrink-only debt write of the suite-budgets steps (`QUENCH_DEBT_WRITE=1`): the next debt list from
//! the judged misses and ceilings.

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
/// current miss and ceiling. Otherwise: a listed miss that now meets its target is removed, a
/// listed miss that is still a miss is tightened (never loosened), a listed miss that could not
/// be judged this sweep is kept, and a miss the list does not hold is not added. A recorded
/// ceiling drops to the measured count when that is lower and is never raised; a bench with a
/// measured count and no recorded ceiling gets one (adding a ceiling does not loosen anything).
pub(super) fn shrink(before: &Debt, judged: &Judgement, ir: &IrCounts) -> Debt {
    if *before == Debt::default() {
        let ceilings = ir
            .iter()
            .filter_map(|(bench, count)| count.map(|count| (bench.clone(), count)))
            .collect();
        return Debt {
            misses: judged.misses.clone(),
            ceilings,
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
    let ceilings = shrink_ceilings(before, ir);
    Debt { misses, ceilings }
}

/// The recorded ceilings shrunk to the measured counts where those are lower, plus a ceiling for
/// each measured bench that has none.
fn shrink_ceilings(before: &Debt, ir: &IrCounts) -> BTreeMap<String, f64> {
    let mut ceilings = BTreeMap::new();
    for (bench, recorded) in &before.ceilings {
        let measured = ir.get(bench).copied().flatten();
        ceilings.insert(
            bench.clone(),
            measured.map_or(*recorded, |count| count.min(*recorded)),
        );
    }
    for (bench, count) in ir {
        if let (Some(count), false) = (count, before.ceilings.contains_key(bench)) {
            ceilings.insert(bench.clone(), *count);
        }
    }
    ceilings
}
