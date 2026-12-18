//! One calibration probe: a fresh process calls a kernel row's word form `k` times on its sample
//! arguments and reports what the calls allocated, what they kept, and the minor faults of the
//! first call. `calibrate.rs` runs probes under callgrind (for Ir) and directly (for bytes, pages).

use std::hint::black_box;

use super::alloc;
use super::samples;
use crate::heap::Heap;
use crate::kernel;

/// Field of `/proc/self/stat` counting the minor faults of the process (its position after the
/// command name, which is in parentheses).
const MINFLT_INDEX: usize = 7;

/// What one probe measured.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Probe {
    /// Bytes allocated per call, averaged over the `k` calls.
    pub alloc_per_call: u64,
    /// Bytes kept live per call, averaged over the `k` calls.
    pub retained_per_call: u64,
    /// Minor faults of the first call.
    pub first_faults: u64,
    /// Minor faults of the second call.
    pub steady_faults: u64,
}

/// The minor faults of this process so far (0 where `/proc` is absent).
fn minor_faults() -> u64 {
    let stat = std::fs::read_to_string("/proc/self/stat").unwrap_or_default();
    let after_command = stat.rsplit_once(')').map_or("", |(_, rest)| rest);
    after_command.split_whitespace().nth(MINFLT_INDEX).and_then(|v| v.parse().ok()).unwrap_or(0)
}

/// The probe that calls nothing: its Ir is the loop's own cost, subtracted from every row's.
pub const HARNESS_ROW: &str = "loop";

/// Runs the probe of row `name` at operand `size`, `k` calls.
pub fn run(name: &str, size: usize, k: u64) -> Result<Probe, String> {
    if name == HARNESS_ROW {
        for _ in 0..k {
            black_box(());
        }
        return Ok(Probe { alloc_per_call: 0, retained_per_call: 0, first_faults: 0, steady_faults: 0 });
    }
    let mut heap = Heap::new();
    let args = samples::args(name, size, &mut heap).ok_or_else(|| format!("no sample for {name}"))?;
    let row = kernel::lookup_name(name).ok_or_else(|| format!("no row {name}"))?;
    let first = call_faults(&mut heap, row, &args);
    let steady = call_faults(&mut heap, row, &args);
    let (total0, live0) = alloc::totals();
    for _ in 0..k {
        black_box(kernel::call_word(&mut heap, row, black_box(&args)));
    }
    let (total1, live1) = alloc::totals();
    Ok(Probe {
        alloc_per_call: (total1 - total0) / k.max(1),
        retained_per_call: live1.saturating_sub(live0) / k.max(1),
        first_faults: first,
        steady_faults: steady,
    })
}

/// The minor faults one call of `row` takes.
fn call_faults(heap: &mut Heap, row: &'static crate::kernel::Prim, args: &[crate::repr::word::Boxed]) -> u64 {
    let before = minor_faults();
    black_box(kernel::call_word(heap, row, black_box(args)));
    minor_faults().saturating_sub(before)
}

impl Probe {
    /// The probe's one output line, parsed back by `parse`.
    #[must_use]
    pub fn line(&self) -> String {
        format!(
            "probe alloc {} retained {} first {} steady {}",
            self.alloc_per_call, self.retained_per_call, self.first_faults, self.steady_faults
        )
    }
}

/// The probe read from its output line (`Probe::line`).
#[must_use]
pub fn parse(text: &str) -> Option<Probe> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let field = |key: &str| words.iter().position(|w| *w == key).and_then(|i| words.get(i + 1)?.parse().ok());
    Some(Probe {
        alloc_per_call: field("alloc")?,
        retained_per_call: field("retained")?,
        first_faults: field("first")?,
        steady_faults: field("steady")?,
    })
}
