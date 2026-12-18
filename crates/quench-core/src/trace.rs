//! Diagnostics and dev switches, read once from the environment.
//!
//! `QUENCH_TRACE` is a comma list of report names, each printed on stderr:
//! * `phases`: time, RSS and live terms after each phase (boot, front end, specialize, print, run).
//!   The partial evaluator's steps are marked too: `spec.setup`, `spec.compile`, `spec.init`,
//!   `spec.args` (the term-to-word transfer of the program and library), `spec.pe`, `spec.to_term`
//!   and `spec.export` (only when a report reads its state).
//! * `rss`: RSS by owner after each phase: term store nodes, word heap objects, residual size.
//! * `residual`: the residual program, one function per line, each named by what it specializes.
//! * `loops`: residual loops (self-calling functions) and the calls and generic rows left in them.
//! * `profile`: the most called residual functions, with what they specialize.
//!
//! `QUENCH_DEV` is a comma list of dev switches:
//! * `closures`: print every residual function as Rust closures only, the reference printer. By
//!   default each function is also printed as register code (`residual::regs`), which runs in place
//!   of its closures wherever the function has no resuming `shift` or variadic parameter. Native
//!   code (`QUENCH_CORE_NATIVE=1`) replaces the closures, so it turns register code off.
//! * `qc-live`: load the QuenchCode modules (listed in `dsl/modules.txt`, read from `dsl/*.qc`) from
//!   disk at start, so edits to the interpreter, PE, rules and languages run without a Rust rebuild.
//!   The directory is `QUENCH_QC_DIR`, or this crate's `dsl/` when it is unset.
//! * `pe-eval`: specialize on terms, not words (`pipeline::specialize`), the reference path.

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

/// The field `key` (e.g. `VmRSS:`) of `/proc/self/status`, in KB (Linux; 0 elsewhere).
#[must_use]
pub fn proc_kb(key: &str) -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    status.lines().find_map(|l| l.strip_prefix(key)?.split_whitespace().next()?.parse().ok()).unwrap_or(0)
}

/// The field of `/proc/self/stat` that counts the process's minor faults: its position after the
/// command name, which is in parentheses.
const MINFLT_INDEX: usize = 7;

/// The minor page faults of this process so far (Linux; 0 elsewhere).
#[must_use]
pub fn minor_faults() -> u64 {
    let stat = std::fs::read_to_string("/proc/self/stat").unwrap_or_default();
    let after_command = stat.rsplit_once(')').map_or("", |(_, rest)| rest);
    after_command.split_whitespace().nth(MINFLT_INDEX).and_then(|v| v.parse().ok()).unwrap_or(0)
}

/// The resident set size of this process in KB (Linux; 0 elsewhere).
#[must_use]
pub fn rss_kb() -> u64 {
    proc_kb("VmRSS:")
}

/// Phase clock: each mark records the phase's time (always, for `--profile-check`) and, under
/// `QUENCH_TRACE=phases`, prints the phase's time, RSS and live terms.
pub struct Phases {
    at: std::cell::Cell<std::time::Instant>,
    origin: std::time::Instant,
    print: bool,
    marks: std::cell::RefCell<Vec<(String, std::time::Duration)>>,
}

impl Phases {
    #[must_use]
    pub fn start() -> Self {
        let now = std::time::Instant::now();
        Self { at: std::cell::Cell::new(now), origin: now, print: on("phases"), marks: std::cell::RefCell::new(Vec::new()) }
    }

    /// Ends `phase`: records its time and prints it when tracing.
    pub fn mark(&self, phase: &str, live_terms: usize) {
        let took = self.at.get().elapsed();
        if self.print {
            eprintln!(
                "phase {phase:<11} {:>9.3} ms  total {:>9.3} ms  rss {:>7} KB  terms {live_terms}",
                ms(took),
                ms(self.origin.elapsed()),
                rss_kb()
            );
        }
        self.marks.borrow_mut().push((phase.to_owned(), took));
        self.at.set(std::time::Instant::now());
    }

    /// Each phase's name and time, in order.
    #[must_use]
    pub fn timings(&self) -> Vec<(String, std::time::Duration)> {
        self.marks.borrow().clone()
    }

    /// Time since the clock started.
    #[must_use]
    pub fn total(&self) -> std::time::Duration {
        self.origin.elapsed()
    }
}

/// Milliseconds per second: every report prints times in ms.
pub const MS: f64 = 1000.0;

/// A duration in milliseconds.
#[must_use]
pub fn ms(d: std::time::Duration) -> f64 {
    d.as_secs_f64() * MS
}
