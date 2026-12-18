//! Kernel cost counters, `QUENCH_TRACE=counters`: what a run executed, counted in register code.
//!
//! Each executed instruction is counted by kind, and each row call by row name. Allocating
//! instructions (rows and closures) are allocations, calls are the call instructions, and fact
//! checks are the calls of the fact rows (`fact`, `leq`, `join`, `assert!`). Retirements are the
//! dependents the term world's facts retired. Off by default: the one check per instruction reads
//! a flag that is set once from the environment.

use std::sync::OnceLock;

use rustc_hash::FxHashMap;

use super::regs::{Code, Ins};
use crate::heap::Heap;
use crate::kernel;
use crate::term::Store;
use crate::trace;

/// Rows of this name check facts (`fact.rs`): their calls are the fact checks.
const FACT_ROWS: [&str; 4] = ["fact", "leq", "join", "assert!"];

/// Rows of the top-row report, by count.
const TOP_ROWS: usize = 15;

/// The instruction kinds, in report order.
const KIND_NAMES: [&str; 13] = [
    "mov", "bin", "heap", "row", "call", "call-value", "tail", "tail-value", "closure", "jump", "branch", "cmp-branch", "ret",
];

/// Whether counting is on (`QUENCH_TRACE=counters`), read once.
#[must_use]
pub fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::trace::on("counters"))
}

/// The counts of one run.
#[derive(Default)]
pub struct Counters {
    kinds: [u64; KIND_NAMES.len()],
    rows: FxHashMap<u32, u64>,
}

/// The kind index of an instruction.
const fn kind(ins: Ins) -> usize {
    match ins {
        Ins::Mov { .. } => 0,
        Ins::Bin { .. } => 1,
        Ins::Heap1 { .. } | Ins::Heap2 { .. } | Ins::Heap3 { .. } => 2,
        Ins::Row { .. } => 3,
        Ins::Call { .. } => 4,
        Ins::CallValue { .. } => 5,
        Ins::Tail { .. } => 6,
        Ins::TailValue { .. } => 7,
        Ins::Closure { .. } => 8,
        Ins::Jump { .. } => 9,
        Ins::Branch { .. } => 10,
        Ins::CmpBranch { .. } => 11,
        Ins::Ret { .. } => 12,
    }
}

/// Counts one instruction about to run in `code`.
pub fn note(counts: &mut Counters, code: &Code, ins: Ins) {
    counts.kinds[kind(ins)] += 1;
    if let Ins::Row { row, .. } = ins {
        *counts.rows.entry(code.rows[usize::from(row)].0.0).or_default() += 1;
    }
}

/// What the run's rows predict: each row's count times its price (`PrimCost::price`), summed. Ir is
/// the predicted instructions (loops and per-item parts at their smallest size); the bytes and the
/// startup pages are the rows' allocations and the code pages their first calls touch.
#[derive(Default, Debug, PartialEq, Eq)]
pub struct Predicted {
    pub ir: u64,
    pub alloc_bytes: u64,
    pub startup_pages: u64,
}

/// The prediction of the rows `counts` counted, by the prices of the kernel table.
#[must_use]
pub fn predicted(counts: &Counters, store: &Store) -> Predicted {
    let mut p = Predicted::default();
    for (&row, &n) in &counts.rows {
        let Some(prim) = kernel::lookup_name(store.name(crate::term::Sym(row))) else { continue };
        let price = prim.cost().price;
        p.ir = p.ir.saturating_add(n.saturating_mul(price.ir));
        p.alloc_bytes = p.alloc_bytes.saturating_add(n.saturating_mul(price.alloc_bytes));
        p.startup_pages = p.startup_pages.saturating_add(price.cold_pages);
    }
    p
}

/// Prints the counts of a run to stderr. `retired` is the number of dependents the facts retired.
pub fn report(counts: &Counters, store: &Store, heap: &Heap, retired: usize) {
    let kinds: Vec<String> = KIND_NAMES.iter().zip(counts.kinds).map(|(name, n)| format!("{name}={n}")).collect();
    eprintln!("counters instructions {}", kinds.join(" "));
    let calls: u64 = counts.kinds[4..8].iter().sum();
    let allocs = counts.kinds[3] + counts.kinds[8];
    let fact_checks: u64 = counts.rows.iter().filter(|(s, _)| FACT_ROWS.contains(&store.name(crate::term::Sym(**s)))).map(|(_, n)| n).sum();
    eprintln!("counters calls={calls} allocs={allocs} fact_checks={fact_checks} retirements={retired}");
    let census: Vec<String> = heap.census().iter().map(|(k, n)| format!("{k}={n}")).collect();
    eprintln!("counters live {}", census.join(" "));
    let p = predicted(counts, store);
    eprintln!("counters predicted Ir {} bytes {} startup-pages {}", p.ir, p.alloc_bytes, p.startup_pages);
    let (rss, hwm) = (trace::proc_kb("VmRSS:"), trace::proc_kb("VmHWM:"));
    eprintln!("counters measured rss {rss} KB peak {hwm} KB minflt {} (heap bytes are not counted in process)", trace::minor_faults());
    eprintln!("counters rows {}", top_rows(counts, store).join(" "));
}

/// The `TOP_ROWS` most-called rows, most first, as `name=count`.
fn top_rows(counts: &Counters, store: &Store) -> Vec<String> {
    let mut rows: Vec<(u64, u32)> = counts.rows.iter().map(|(&s, &n)| (n, s)).collect();
    rows.sort_unstable_by(|a, b| b.cmp(a));
    rows.iter().take(TOP_ROWS).map(|&(n, s)| format!("{}={n}", store.name(crate::term::Sym(s)))).collect()
}
