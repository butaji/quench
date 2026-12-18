//! `QUENCH_TRACE=why`: the time report of `quench-lua-core --why time`. It is static by default: no
//! run, a residual function's predicted entries (`predicted_entries`, the static call graph) times
//! its priced cost per entry, a range between the cheapest and the dearest path. A counted run
//! (`--why counted`) adds the entries it counted, the counted Ir (entries times the midpoint), and the
//! drift: counted entries over predicted entries, which a branch or a loop's trip count moves away
//! from 1. The startup pages are the code pages the rows the reported functions call touch (once each).

use std::cmp::Reverse;

use rustc_hash::FxHashMap;

use super::report::origins;
use crate::cost::residual::{FnCost, main_calls, of_residual, predicted_entries};
use crate::kernel;
use crate::kernel::Machine;
use crate::term::{Sym, T};

/// The functions shown, by predicted (or counted) cost.
const TOP: usize = 15;
/// A drift inside `[DRIFT_LOW, DRIFT_HIGH]` is the model agreeing with the run.
const DRIFT_LOW: f64 = 0.8;
const DRIFT_HIGH: f64 = 1.25;
/// Characters of an origin shown per line.
const ORIGIN_CHARS: usize = 48;
/// The divisor that makes two costs their midpoint.
const HALF: u64 = 2;
/// The width of the measured columns (counted Ir and entries), blank in a static report.
const MEASURED_WIDTH: usize = 23;

/// One residual function's line: its predicted entries, its priced cost per entry along the cheapest
/// and the dearest path, and the entries a counted run entered it with.
struct Line {
    index: usize,
    /// A loop's trip count is dynamic: its line is its cost per iteration, not a predicted total.
    is_loop: bool,
    predicted: u64,
    cheap_ir: u64,
    dear_ir: u64,
    entries: Option<u64>,
}

impl Line {
    fn lo(&self) -> u64 {
        self.predicted.saturating_mul(self.cheap_ir)
    }

    fn hi(&self) -> u64 {
        self.predicted.saturating_mul(self.dear_ir)
    }

    /// The predicted total, which a loop does not have (its entries are its trip count).
    fn total(&self) -> Option<(u64, u64)> {
        (!self.is_loop).then(|| (self.lo(), self.hi()))
    }

    fn counted_ir(&self) -> Option<u64> {
        let mid = self.cheap_ir.saturating_add(self.dear_ir) / HALF;
        self.entries.map(|e| e.saturating_mul(mid))
    }

    fn drift(&self) -> Option<f64> {
        let entries = self.entries?;
        (self.predicted > 0).then(|| entries as f64 / self.predicted as f64)
    }
}

/// The lines of the functions the static graph reaches or the run entered, from the costs.
fn lines(costs: &[FnCost], predicted: &[u64], counts: Option<&[u64]>) -> Vec<Line> {
    (0..costs.len())
        .map(|index| Line {
            index,
            is_loop: costs[index].is_loop(),
            predicted: predicted[index],
            cheap_ir: costs[index].best_priced.ir,
            dear_ir: costs[index].worst_priced.ir,
            entries: counts.map(|c| c.get(index).copied().unwrap_or(0)),
        })
        .filter(|l| l.predicted > 0 || l.entries.is_some_and(|e| e > 0))
        .collect()
}

/// The code pages the distinct rows of the reported functions touch on their first calls.
fn startup_pages(costs: &[FnCost], lines: &[Line]) -> u64 {
    let mut names: Vec<&'static str> = lines.iter().flat_map(|l| costs[l.index].rows.iter().copied()).collect();
    names.sort_unstable();
    names.dedup();
    names.iter().filter_map(|n| kernel::lookup_name(n)).map(|p| p.cost().price.cold_pages).sum()
}

/// Prints the time report: totals, then the costliest functions, with provenance, the predicted and
/// (for a counted run) the counted cost, and the drift. `counts` is the call profile of a run.
pub(super) fn time(m: &mut Machine, counts: Option<&[u64]>, code: T) {
    let from = origins(m);
    let costs = of_residual(&m.store, code, &from);
    let predicted = predicted_entries(&costs, &main_calls(&m.store, code, &from));
    let lines = lines(&costs, &predicted, counts);
    let mut order: Vec<(Reverse<u64>, usize)> =
        lines.iter().enumerate().map(|(i, l)| (Reverse(l.counted_ir().unwrap_or(l.hi())), i)).collect();
    order.sort_unstable();
    print_totals(&costs, &predicted, &lines, counts.is_some());
    print_header(counts.is_some());
    for (rank, &(_, i)) in order.iter().take(TOP).enumerate() {
        print_line(rank + 1, &lines[i], &from, &costs[lines[i].index].name);
    }
}

fn print_totals(costs: &[FnCost], predicted: &[u64], lines: &[Line], counted: bool) {
    let totals: Vec<(u64, u64)> = lines.iter().filter_map(Line::total).collect();
    let lo: u64 = totals.iter().map(|t| t.0).sum();
    let hi: u64 = totals.iter().map(|t| t.1).sum();
    let loops = lines.iter().filter(|l| l.is_loop).count();
    let dynamic = predicted.iter().filter(|&&n| n == 0).count();
    let pages = startup_pages(costs, lines);
    let variable: u64 = lines.iter().map(|l| costs[l.index].variable).sum();
    eprintln!("why time ({}): {} residual functions reached", if counted { "counted run" } else { "static, no run" }, lines.len());
    eprintln!("  predicted Ir {lo}..{hi} (straight-line functions); {loops} loops per iteration; startup pages {pages}; rows with variable size {variable}");
    eprintln!("  {dynamic} residual functions have no static entry count (entered through values): their cost is dynamic");
    if counted {
        let counted_ir: u64 = lines.iter().filter_map(Line::counted_ir).sum();
        eprintln!("  counted Ir {counted_ir} (entries x midpoint of the priced paths)");
    }
}

fn print_header(counted: bool) {
    let measured = if counted { "counted_Ir    entries" } else { "" };
    eprintln!("{:>4} {measured:<MEASURED_WIDTH$} {:>10} {:>20} {:>7}  origin", "rank", "pred_entries", "pred_Ir", "drift");
}

fn print_line(rank: usize, l: &Line, from: &FxHashMap<Sym, String>, name: &Sym) {
    let origin = from.get(name).map_or("?", String::as_str);
    let origin: String = origin.chars().take(ORIGIN_CHARS).collect();
    let (drift, flag) = match l.drift() {
        None => ("-".to_owned(), ""),
        Some(d) => (format!("{d:.2}"), if (DRIFT_LOW..=DRIFT_HIGH).contains(&d) { "" } else { " !" }),
    };
    let measured = match (l.counted_ir(), l.entries) {
        (Some(ir), Some(e)) => format!("{ir:>12} {e:>10}"),
        _ => " ".repeat(MEASURED_WIDTH),
    };
    let predicted = if l.is_loop { format!("{:>10} {:>20}", "loop", format!("{}..{} /it", l.cheap_ir, l.dear_ir)) } else { format!("{:>10} {:>20}", l.predicted, format!("{}..{}", l.lo(), l.hi())) };
    eprintln!("{rank:>4} {measured} {predicted} {drift:>6}{flag} {origin}");
}
