//! Diagnostics and dev switches, read once from the environment.
//!
//! `QUENCH_TRACE` is a comma list of report names, each printed on stderr:
//! * `phases`: time, RSS and live terms after each phase (boot, front end, specialize, print, run).
//! * `rss`: RSS by owner after each phase: term store nodes, word heap objects, residual size.
//! * `residual`: the residual program, one function per line, each named by what it specializes.
//! * `loops`: residual loops (self-calling functions) and the calls and generic rows left in them.
//! * `profile`: the most called residual functions, with what they specialize.
//!
//! `QUENCH_DEV` is a comma list of dev switches:
//! * `qc-live`: load the QuenchCode sources (`dsl/*.qc`) from disk at start, so edits to the
//!   interpreter, PE, rules and languages run without a Rust rebuild. The directory is
//!   `QUENCH_QC_DIR`, or this crate's `dsl/` when it is unset.

use std::sync::OnceLock;

fn names(var: &'static str, cell: &'static OnceLock<Vec<String>>) -> &'static [String] {
    cell.get_or_init(|| {
        std::env::var(var).map(|v| v.split(',').map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()).collect()).unwrap_or_default()
    })
}

/// Whether the report `name` is on in `QUENCH_TRACE`.
#[must_use]
pub fn on(name: &str) -> bool {
    static TRACE: OnceLock<Vec<String>> = OnceLock::new();
    names("QUENCH_TRACE", &TRACE).iter().any(|n| n == name || n == "all")
}

/// Whether the dev switch `name` is on in `QUENCH_DEV`.
#[must_use]
pub fn dev(name: &str) -> bool {
    static DEV: OnceLock<Vec<String>> = OnceLock::new();
    names("QUENCH_DEV", &DEV).iter().any(|n| n == name)
}

/// The resident set size of this process in KB (Linux; 0 elsewhere).
#[must_use]
pub fn rss_kb() -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    status
        .lines()
        .find_map(|l| l.strip_prefix("VmRSS:"))
        .and_then(|v| v.trim().trim_end_matches("kB").trim().parse().ok())
        .unwrap_or(0)
}

/// Phase clock for `QUENCH_TRACE=phases`: each mark prints the phase's time, RSS and live terms.
pub struct Phases {
    at: Option<std::cell::Cell<std::time::Instant>>,
    origin: std::time::Instant,
}

impl Phases {
    #[must_use]
    pub fn start() -> Self {
        let now = std::time::Instant::now();
        Self { at: on("phases").then(|| std::cell::Cell::new(now)), origin: now }
    }

    /// Ends `phase`: prints its time, the time since start, RSS and the live term count.
    pub fn mark(&self, phase: &str, live_terms: usize) {
        if let Some(t) = &self.at {
            let took = t.get().elapsed();
            eprintln!(
                "phase {phase:<11} {:>9.3} ms  total {:>9.3} ms  rss {:>7} KB  terms {live_terms}",
                took.as_secs_f64() * MS,
                self.origin.elapsed().as_secs_f64() * MS,
                rss_kb()
            );
            t.set(std::time::Instant::now());
        }
    }
}

const MS: f64 = 1000.0;
