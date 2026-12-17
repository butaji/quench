//! The `--profile-check` report: startup times, the residual's size, and the loops ranked by
//! their cost per iteration (`cost::residual`), with what each one calls and what is generic.

use std::cmp::Reverse;

use rustc_hash::FxHashMap;

use super::Printed;
use super::report::origins;
use crate::cost::residual::{Entry, FnCost, of_residual, size};
use crate::cost::{Cost, WORD_BYTES};
use crate::kernel::Machine;
use crate::residual::exec::Program;
use crate::term::{Store, Sym};
use crate::trace::{self, Phases, ms};

/// Estimated bytes of one printed node: its closure and the slots it reads.
const NODE_BYTES: u64 = 48;
/// The loops shown, hottest first.
const TOP_LOOPS: usize = 15;
/// Characters of an origin shown in the loop table.
const ORIGIN_CHARS: usize = 30;

pub(super) fn report(m: &mut Machine, printed: &Printed, clock: &Phases) {
    let origins = origins(m);
    let costs = of_residual(&m.store, printed.code, &origins);
    clock.mark("cost", m.store.live());
    print_startup(clock);
    print_size(&m.store, printed);
    print_loops(&m.store, &costs, &origins);
}

fn print_startup(clock: &Phases) {
    println!("startup (measured on this host)");
    for (phase, took) in clock.timings() {
        println!("  {phase:<12} {:>10.3} ms", ms(took));
    }
    println!("  {:<12} {:>10.3} ms", "total", ms(clock.total()));
    println!("  {:<12} {:>10} KB", "rss", trace::rss_kb());
}

fn print_size(st: &Store, printed: &Printed) {
    let nodes = size(st, printed.code);
    let constants = u64::try_from(printed.program.constants.len()).unwrap_or(u64::MAX);
    let bytes = nodes * NODE_BYTES + constants * WORD_BYTES;
    println!("residual");
    println!("  functions {}", printed.program.funcs.len());
    println!("  nodes {nodes}");
    println!(
        "  printed bytes ~{bytes} (estimate: nodes x {NODE_BYTES} + constants x {WORD_BYTES})"
    );
}

fn print_loops(st: &Store, costs: &[FnCost], origins: &FxHashMap<Sym, String>) {
    let mut loops: Vec<&FnCost> = costs.iter().filter(|c| c.is_loop()).collect();
    loops.sort_by_key(|c| Reverse(per_iteration(c).units()));
    println!(
        "loops: {} of {} residual functions",
        loops.len(),
        costs.len()
    );
    if loops.is_empty() {
        return;
    }
    println!(
        "{:>4} {:>9} {:<30} {:>6} {:>6} {:>6} {:>5} {:>5} {:>6} {:>7} {:>4}  generic calls",
        "rank",
        "Ir/it",
        "origin",
        "ops",
        "loads",
        "stores",
        "br",
        "calls",
        "allocs",
        "bytes",
        "var"
    );
    for (rank, c) in loops.iter().take(TOP_LOOPS).enumerate() {
        print_loop(st, origins, rank + 1, c);
    }
    let top = &loops[..loops.len().min(TOP_LOOPS)];
    let total: u64 = top.iter().map(|c| per_iteration(c).units()).sum();
    println!(
        "Ir per iteration: hottest loop {}, top {} loops together {total}",
        per_iteration(top[0]).units(),
        top.len()
    );
}

/// What one iteration of a loop costs: the midpoint of its dearest and cheapest paths, the same
/// expectation the counted run uses (`cost::Entry::expected`).
fn per_iteration(c: &FnCost) -> Cost {
    c.worst.midpoint(c.best)
}

fn print_loop(st: &Store, origins: &FxHashMap<Sym, String>, rank: usize, c: &FnCost) {
    let k = per_iteration(c);
    let origin: String = origins
        .get(&c.name)
        .map_or_else(|| "?".into(), |o| o.chars().take(ORIGIN_CHARS).collect());
    let generic: Vec<&str> = c
        .generic
        .iter()
        .map(|&g| origins.get(&g).map_or_else(|| st.name(g), String::as_str))
        .collect();
    let generic = if generic.is_empty() {
        "-".to_owned()
    } else {
        generic.join(", ")
    };
    println!(
        "{rank:>4} {:>9} {origin:<30} {:>6} {:>6} {:>6} {:>5} {:>5} {:>6} {:>7} {:>4}  {generic}",
        k.units(),
        k.ops,
        k.loads,
        k.stores,
        k.branches,
        k.calls,
        k.allocs,
        k.alloc_bytes,
        c.variable
    );
}

/// The paths a counted run reports: each entry's dearest, cheapest and expected cost.
const PATHS: [(&str, fn(&Entry) -> Cost); 3] = [("worst", |e| e.worst), ("best", |e| e.best), ("expected", Entry::expected)];

/// `QUENCH_TRACE=cost`: the work the run executed. Each printed function's cost per entry (its
/// dearest branch, its cheapest, and their midpoint; `Func::entry`) times its entries from the call
/// profile, summed. Printed as
/// `cost-counted <path> ops=.. loads=.. ...`, the input of `tools/fit-cost.py`.
pub(super) fn counted(counts: &[u64], program: &Program) {
    for (path, pick) in PATHS {
        let total = program
            .funcs
            .iter()
            .zip(counts)
            .fold(Cost::ZERO, |acc, (f, &entries)| acc + pick(&f.entry).scale(entries));
        eprintln!(
            "cost-counted {path} ops={} loads={} stores={} branches={} calls={} allocs={} alloc_bytes={} units={}",
            total.ops,
            total.loads,
            total.stores,
            total.branches,
            total.calls,
            total.allocs,
            total.alloc_bytes,
            total.units()
        );
    }
}
