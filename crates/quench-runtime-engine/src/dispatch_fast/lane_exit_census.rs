//! The `lane-exit` trace: per opcode, the records that left the lane for the general path and those
//! whose general step the lane ran in place (`general_step`), printed at exit, most frequent first.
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

static REPORT: std::sync::Once = std::sync::Once::new();

/// Counts the record of `op` leaving its fast row as `departure`, where the trace channel is on.
pub(super) fn note(departure: Departure, op: Op) {
    if !quench_runtime::trace::Channel::LaneExit.on() {
        return;
    }
    REPORT.call_once(|| {
        // SAFETY: `report` is an `extern "C" fn()` that touches only statics.
        unsafe { libc::atexit(report) };
    });
    COUNTS[op as usize][departure as usize].fetch_add(1, Ordering::Relaxed);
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
}
