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
use super::row::{HEAP_ROWS, HeapRow};
use crate::kernel;
use crate::term::Store;
use crate::trace;

/// Rows of this name check facts (`fact.rs`): their calls are the fact checks.
const FACT_ROWS: [&str; 4] = ["fact", "leq", "join", "assert!"];

/// Rows of the top-row report, by count.
const TOP_ROWS: usize = 15;
/// Functions of the top-function report, by instructions executed.
const TOP_FUNCS: usize = 10;

/// The instruction kinds, in report order.
const KIND_NAMES: [&str; 16] = [
    "mov", "bin", "heap", "row", "call", "call-value", "tail", "tail-value", "closure", "jump", "branch", "cmp-branch", "ret",
    "enter", "leave", "abort",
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
    /// The hot heap rows executed, by `HeapRow::ALL` index.
    heap_rows: [u64; HEAP_ROWS],
    /// The instructions executed in each function, by function index.
    funcs: Vec<u64>,
    /// The static calls made, by (caller, callee) function index.
    edges: FxHashMap<(u32, u32), u64>,
}

/// The kind index of an instruction.
const fn kind(ins: Ins) -> usize {
    match ins {
        Ins::Mov { .. } => 0,
        Ins::Add(_) | Ins::Sub(_) | Ins::Mul(_) | Ins::Lt(_) | Ins::Le(_) | Ins::Eq(_) => 1,
        Ins::Load(_) | Ins::Item(_) | Ins::Store(_) | Ins::ListP(_) | Ins::IntP(_) | Ins::FnP(_) | Ins::Len(_) | Ins::FnArity(_) | Ins::SiteGet(_) => 2,
        Ins::Heap1 { .. } | Ins::Heap2 { .. } | Ins::Heap3 { .. } => 2,
        Ins::Row { .. } => 3,
        Ins::Call { .. } => 4,
        Ins::CallValue { .. } => 5,
        Ins::Tail { .. } => 6,
        Ins::TailValue { .. } => 7,
        Ins::Closure { .. } => 8,
        _ => flow_kind(ins),
    }
}

const JUMP_KIND: usize = 9;
const BRANCH_KIND: usize = 10;
const CMP_BRANCH_KIND: usize = 11;
const RET_KIND: usize = 12;
const ENTER_KIND: usize = 13;
const LEAVE_KIND: usize = 14;
const ABORT_KIND: usize = 15;

/// The kind index of a jump, a branch, a return or an escape.
const fn flow_kind(ins: Ins) -> usize {
    match ins {
        Ins::Jump { .. } => JUMP_KIND,
        Ins::Branch { .. } => BRANCH_KIND,
        Ins::CmpBranch { .. } => CMP_BRANCH_KIND,
        Ins::Ret { .. } => RET_KIND,
        Ins::Enter { .. } => ENTER_KIND,
        Ins::Leave => LEAVE_KIND,
        _ => ABORT_KIND,
    }
}

/// Counts one instruction about to run in `code`.
pub fn note(counts: &mut Counters, func: u32, code: &Code, ins: Ins) {
    counts.kinds[kind(ins)] += 1;
    let f = func as usize;
    if counts.funcs.len() <= f {
        counts.funcs.resize(f + 1, 0);
    }
    counts.funcs[f] += 1;
    if let Ins::Call { func: callee, .. } | Ins::Tail { func: callee, .. } = ins {
        *counts.edges.entry((func, callee)).or_default() += 1;
    }
    if let Ins::Row { row, .. } = ins {
        *counts.rows.entry(code.rows[usize::from(row)].0.0).or_default() += 1;
    }
    if let Some((row, _, _)) = ins.heap_call() {
        counts.heap_rows[row as usize] += 1;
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
    report_heap_rows(counts);
}

/// Prints the hot heap rows executed, by name, in row order.
fn report_heap_rows(counts: &Counters) {
    let heap: Vec<String> = HeapRow::ALL.iter().zip(counts.heap_rows).filter(|(_, n)| *n > 0).map(|(r, n)| format!("{}={n}", r.name())).collect();
    eprintln!("counters heap-rows {}", heap.join(" "));
}

/// Prints the `TOP_FUNCS` functions that executed the most instructions, most first, with their
/// labels (`QUENCH_CORE_PROFILE` keeps them) or indices.
pub fn report_funcs(counts: &Counters, program: &super::exec::Program) {
    let mut funcs: Vec<(u64, usize)> = counts.funcs.iter().enumerate().map(|(i, &n)| (n, i)).collect();
    funcs.sort_unstable_by(|a, b| b.cmp(a));
    let total: u64 = counts.funcs.iter().sum();
    eprintln!("counters functions total {total}");
    for (n, i) in funcs.into_iter().take(TOP_FUNCS) {
        let label = program.funcs.get(i).map_or("", |f| f.label.as_str());
        eprintln!("counters function #{i} {n} {label}");
    }
    let mut edges: Vec<(u64, (u32, u32))> = counts.edges.iter().map(|(&e, &n)| (n, e)).collect();
    edges.sort_unstable_by(|a, b| b.cmp(a));
    for (n, (caller, callee)) in edges.into_iter().take(TOP_FUNCS) {
        let label = program.funcs.get(caller as usize).map_or("", |f| f.label.as_str());
        eprintln!("counters call #{caller} -> #{callee} {n} {}", label.chars().take(150).collect::<String>());
    }
}

/// The `TOP_ROWS` most-called rows, most first, as `name=count`.
fn top_rows(counts: &Counters, store: &Store) -> Vec<String> {
    let mut rows: Vec<(u64, u32)> = counts.rows.iter().map(|(&s, &n)| (n, s)).collect();
    rows.sort_unstable_by(|a, b| b.cmp(a));
    rows.iter().take(TOP_ROWS).map(|&(n, s)| format!("{}={n}", store.name(crate::term::Sym(s)))).collect()
}
