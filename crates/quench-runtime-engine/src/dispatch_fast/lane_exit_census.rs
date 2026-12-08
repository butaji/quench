//! The `lane-exit` trace: per opcode, the records that left the lane for the general path and those
//! whose general step the lane ran in place (`general_step`), printed at exit, most frequent first,
//! then the records (function and pc) that left most often.
use quench_runtime::bytecode::Op;
use std::sync::atomic::{AtomicU64, Ordering};

/// How a record left its fast row.
#[derive(Clone, Copy)]
pub(super) enum Departure {
    /// The lane exited at the record: its activations became frames the general path runs.
    Exit,
    /// The record's general step ran in the lane, beside or inside its frame.
    Step,
}

const DEPARTURES: usize = 2;

static COUNTS: [[AtomicU64; DEPARTURES]; Op::COUNT] =
    [const { [const { AtomicU64::new(0) }; DEPARTURES] }; Op::COUNT];

/// Per record (function, pc, departure), its opcode and count: a diagnostic table, kept only while the
/// channel is on.
static SITES: std::sync::Mutex<std::collections::BTreeMap<(u32, usize, u8), (Op, u64)>> =
    std::sync::Mutex::new(std::collections::BTreeMap::new());

/// How many of the most frequent records the report lists.
const REPORTED_SITES: usize = 24;

static REPORT: std::sync::Once = std::sync::Once::new();

/// Counts the record of `op` at `pc` of `function` leaving its fast row as `departure`, where the trace
/// channel is on.
pub(super) fn note(departure: Departure, op: Op, function: u32, pc: usize) {
    if !quench_runtime::trace::Channel::LaneExit.on() {
        return;
    }
    REPORT.call_once(|| {
        // SAFETY: `report` is an `extern "C" fn()` that touches only statics.
        unsafe { libc::atexit(report) };
    });
    COUNTS[op as usize][departure as usize].fetch_add(1, Ordering::Relaxed);
    if let Ok(mut sites) = SITES.lock() {
        sites
            .entry((function, pc, departure as u8))
            .or_insert((op, 0))
            .1 += 1;
    }
}

extern "C" fn report() {
    let count =
        |op: usize, departure: Departure| COUNTS[op][departure as usize].load(Ordering::Relaxed);
    let mut ranked: Vec<(u64, u64, Op)> = (0..Op::COUNT)
        .filter_map(|op| {
            Some((
                count(op, Departure::Exit),
                count(op, Departure::Step),
                Op::from_index(op)?,
            ))
        })
        .filter(|(exits, steps, _)| exits + steps != 0)
        .collect();
    ranked.sort_by_key(|(exits, steps, _)| std::cmp::Reverse(exits + steps));
    for (exits, steps, op) in ranked {
        eprintln!("lane-exit {op:?} exits={exits} steps={steps}");
    }
    report_sites();
}

/// The records that left most often: `lane-exit-site fn=F pc=P exit|step OP count`.
fn report_sites() {
    let Ok(sites) = SITES.lock() else {
        return;
    };
    let mut ranked: Vec<_> = sites.iter().collect();
    ranked.sort_by_key(|(_, (_, count))| std::cmp::Reverse(*count));
    for ((function, pc, departure), (op, count)) in ranked.into_iter().take(REPORTED_SITES) {
        let kind = if *departure == Departure::Exit as u8 {
            "exit"
        } else {
            "step"
        };
        eprintln!("lane-exit-site fn={function} pc={pc} {kind} {op:?} {count}");
    }
}
