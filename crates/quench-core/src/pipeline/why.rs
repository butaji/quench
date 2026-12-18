//! `QUENCH_TRACE=why`: the time report of `quench-lua-core --why time`. A residual function's
//! counted cost is its entries in the run (the call profile) times its expected cost per entry
//! (`Entry::expected`, the cost model). Its predicted cost is the same per-entry cost times the
//! entries the static call graph predicts (`predicted_entries`, no run). The drift is counted
//! entries over predicted entries: a branch or a loop's trip count moves it away from 1.

use rustc_hash::FxHashMap;

use super::report::origins;
use crate::cost::residual::{main_calls, of_residual, predicted_entries};
use crate::kernel::Machine;
use crate::residual::exec::Program;
use crate::term::{Sym, T};

/// The functions shown, by counted cost.
const TOP: usize = 15;
/// A drift inside `[DRIFT_LOW, DRIFT_HIGH]` is the model agreeing with the run.
const DRIFT_LOW: f64 = 0.8;
const DRIFT_HIGH: f64 = 1.25;
/// Characters of an origin (or of the source, when no origin is known) shown per line.
const ORIGIN_CHARS: usize = 48;

/// One residual function's line: its entries counted and predicted, and its cost per entry.
struct Row {
    index: usize,
    entries: u64,
    predicted: u64,
    per_entry: u64,
}

impl Row {
    fn counted_ir(&self) -> u64 {
        self.entries.saturating_mul(self.per_entry)
    }

    fn predicted_ir(&self) -> u64 {
        self.predicted.saturating_mul(self.per_entry)
    }

    fn drift(&self) -> f64 {
        self.entries as f64 / self.predicted as f64
    }
}

/// Prints the time report of a run: the top residual functions by counted cost, with provenance,
/// predicted cost and drift, and the totals. `counts` is the call profile, one entry per function.
pub(super) fn time(m: &mut Machine, program: &Program, counts: &[u64], code: T) {
    let from = origins(m);
    let costs = of_residual(&m.store, code, &from);
    let predicted = predicted_entries(&costs, &main_calls(&m.store, code, &from));
    let mut rows: Vec<Row> = (0..costs.len().min(counts.len()))
        .map(|index| Row {
            index,
            entries: counts[index],
            predicted: predicted[index],
            per_entry: program.funcs[index].entry.expected().units(),
        })
        .filter(|r| r.entries > 0 || r.predicted > 0)
        .collect();
    rows.sort_by_key(|r| std::cmp::Reverse(r.counted_ir()));
    let totals = (rows.iter().map(Row::counted_ir).sum::<u64>(), rows.iter().map(Row::predicted_ir).sum::<u64>());
    eprintln!("why time: {} residual functions entered; counted Ir {}, predicted Ir {}", rows.len(), totals.0, totals.1);
    eprintln!("{:>4} {:>12} {:>10} {:>10} {:>12} {:>7}  origin", "rank", "counted_Ir", "entries", "pred_ent", "pred_Ir", "drift");
    for (rank, r) in rows.iter().take(TOP).enumerate() {
        print_row(rank + 1, r, &from, &costs[r.index].name, &program.funcs[r.index].label);
    }
}

fn print_row(rank: usize, r: &Row, from: &FxHashMap<Sym, String>, name: &Sym, label: &str) {
    let origin = from.get(name).map_or(label, String::as_str);
    let origin: String = origin.chars().take(ORIGIN_CHARS).collect();
    let (drift, flag) = if r.predicted == 0 {
        ("-".to_owned(), " unreached")
    } else {
        let d = r.drift();
        (format!("{d:.2}"), if (DRIFT_LOW..=DRIFT_HIGH).contains(&d) { "" } else { " !" })
    };
    eprintln!(
        "{rank:>4} {:>12} {:>10} {:>10} {:>12} {drift:>6}{flag} {origin}",
        r.counted_ir(),
        r.entries,
        r.predicted,
        r.predicted_ir()
    );
}
