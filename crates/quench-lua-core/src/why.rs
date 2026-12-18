//! `quench-lua-core --why <mode> FILE.lua [args...]`: one run of the program with the reports that
//! answer one cost question. A mode turns its `QUENCH_TRACE` reports on for the process (they are
//! read once, so this runs first in `main`) and the words path, which carries them. Reports go to
//! stderr; the program's output stays on stdout.

use quench_core::trace::MS;
use quench_core::trace::Phases;

/// The flag that selects a mode.
pub const WHY_FLAG: &str = "--why";
const TRACE_ENV: &str = "QUENCH_TRACE";
const WORDS_ENV: &str = "QUENCH_CORE_WORDS";

/// The questions `--why` answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// The residual functions that cost the most, predicted from the program alone (no run).
    Time,
    /// The same, with the entries one run counted and the drift against the prediction.
    Counted,
    /// The phases from reading the file to the run, and the costliest marks of the biggest one.
    Startup,
    /// Resident memory at the peak and at exit, split into the image and the owners' counts.
    Rss,
}

impl Mode {
    /// The mode named `name`, if any.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "time" => Some(Self::Time),
            "counted" => Some(Self::Counted),
            "startup" => Some(Self::Startup),
            "rss" => Some(Self::Rss),
            _ => None,
        }
    }

    /// Whether the mode runs the program (`Time` only specializes it).
    #[must_use]
    pub fn runs(self) -> bool {
        self != Self::Time
    }

    /// The `QUENCH_TRACE` reports this mode prints.
    fn traces(self) -> &'static [&'static str] {
        match self {
            Self::Time => &["why"],
            Self::Counted => &["why", "counters"],
            Self::Startup => &[],
            Self::Rss => &["rss"],
        }
    }
}

/// Parses the arguments after `--why`: the mode, then the program and its arguments.
pub fn parse(args: &[String]) -> Result<(Mode, &[String]), String> {
    let Some((name, rest)) = args.split_first() else {
        return Err("--why needs a mode: time, counted, startup or rss".into());
    };
    let mode = Mode::parse(name).ok_or_else(|| format!("unknown --why mode {name:?}: time, counted, startup or rss"))?;
    Ok((mode, rest))
}

/// Prints the report of `mode` after the run. `startup` prints from the phase clock; `time` prints
/// during the run, from quench-core's `why` report.
pub fn report(mode: Mode, clock: &Phases) {
    match mode {
        Mode::Time | Mode::Counted => {}
        Mode::Startup => startup(clock),
        Mode::Rss => rss(),
    }
}

/// `--why rss`: the owner snapshots taken after each phase (`rss` trace), the peak and the exit.
/// The process cannot split its anonymous memory by byte, so the owners are shown as counts; the
/// image is the file-backed part of the resident set.
fn rss() {
    let rows = quench_core::pipeline::owner_rows();
    let [peak, exit, anon, image] = ["VmHWM:", "VmRSS:", "RssAnon:", "RssFile:"].map(quench_core::trace::proc_kb);
    eprintln!("why rss: peak {peak} KB (VmHWM), exit {exit} KB = anon {anon} + image {image} KB (RssFile)");
    eprintln!("{:<8} {:>9} {:>10} {:>10} {:>9}  at", "phase", "rss_kb", "terms", "heap_obj", "residual");
    let peak_row = rows.iter().enumerate().max_by_key(|(_, r)| r.rss_kb).map(|(i, _)| i);
    for (i, row) in rows.iter().enumerate() {
        let at = match (Some(i) == peak_row, i + 1 == rows.len()) {
            (true, true) => "peak, exit",
            (true, false) => "peak",
            (false, true) => "exit",
            (false, false) => "",
        };
        eprintln!("{:<8} {:>9} {:>10} {:>10} {:>9}  {at}", row.phase, row.rss_kb, row.terms, row.heap_objects, row.residual_fns);
    }
}

/// Each reported phase, and the phase marks it sums (`PE` also takes the `spec.*` steps).
const PHASES: [(&str, &[&str]); 6] = [
    ("load", &["read", "load"]),
    ("parse", &["parse"]),
    ("lower", &["lower"]),
    ("PE", &["library", "specialize"]),
    ("print", &["print"]),
    (RUN_PHASE, &["run"]),
];
const PE_STEPS: &str = "spec.";
/// The run itself: every operation until exit, which the marks cannot split into the first one.
const RUN_PHASE: &str = "first op";
/// Marks shown inside the biggest phase.
const TOP_ITEMS: usize = 5;

/// The phase a mark belongs to, if it is reported.
fn phase_of(mark: &str) -> Option<&'static str> {
    let pe_step = mark.starts_with(PE_STEPS);
    PHASES.iter().find(|(_, marks)| marks.contains(&mark) || (pe_step && marks.contains(&"library"))).map(|(name, _)| *name)
}

/// `--why startup`: each phase's time in ms (instructions are not sampled in process, so the
/// phases are timed, not counted), and the costliest marks inside the biggest phase.
fn startup(clock: &Phases) {
    let mut sums: Vec<(&str, f64, Vec<(String, f64)>)> = PHASES.iter().map(|(name, _)| (*name, 0.0, Vec::new())).collect();
    for (mark, took) in clock.timings() {
        let Some(name) = phase_of(&mark) else { continue };
        let ms = took.as_secs_f64() * MS;
        if let Some(sum) = sums.iter_mut().find(|s| s.0 == name) {
            sum.1 += ms;
            sum.2.push((mark, ms));
        }
    }
    let total = clock.total().as_secs_f64() * MS;
    eprintln!("why startup: {total:.3} ms to exit; instructions not sampled in process, times in ms");
    for (name, ms, _) in &sums {
        eprintln!("  {name:<9} {ms:>10.3} ms {:>5.1}%", ms / total * 100.0);
    }
    let startup = sums.iter().filter(|s| s.0 != RUN_PHASE);
    let Some((name, _, items)) = startup.max_by(|a, b| a.1.total_cmp(&b.1)) else { return };
    let mut items = items.clone();
    items.sort_by(|a, b| b.1.total_cmp(&a.1));
    eprintln!("top items in {name}:");
    for (mark, ms) in items.iter().take(TOP_ITEMS) {
        eprintln!("  {mark:<14} {ms:>10.3} ms");
    }
}

/// Turns the mode's reports on, merged with any `QUENCH_TRACE` already set, and selects the words
/// path. Must run before any trace or path is read, while the process is single-threaded.
pub fn enable(mode: Mode) {
    let mut names: Vec<String> = std::env::var(TRACE_ENV).map(|v| v.split(',').map(str::to_owned).collect()).unwrap_or_default();
    names.extend(mode.traces().iter().map(|&t| t.to_owned()));
    // SAFETY: called first in `main`, before any thread is started and before any environment read.
    unsafe {
        std::env::set_var(TRACE_ENV, names.join(","));
        std::env::set_var(WORDS_ENV, "1");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn parses_the_mode_then_the_program() {
        let args = words(&["time", "richards.lua", "1", "1", "1"]);
        let (mode, rest) = parse(&args).expect("time is a mode");
        assert_eq!(mode, Mode::Time);
        assert_eq!(rest, &words(&["richards.lua", "1", "1", "1"])[..]);
    }

    #[test]
    fn startup_is_a_mode_of_its_own() {
        assert_eq!(Mode::parse("startup"), Some(Mode::Startup));
        assert_eq!(phase_of("spec.pe"), Some("PE"));
        assert_eq!(phase_of("read"), Some("load"));
        assert_eq!(phase_of("cost"), None);
    }

    #[test]
    fn rss_is_a_mode_that_turns_the_owner_report_on() {
        assert_eq!(Mode::parse("rss"), Some(Mode::Rss));
        assert_eq!(Mode::Rss.traces(), &["rss"][..]);
    }

    #[test]
    fn rejects_a_missing_or_unknown_mode() {
        assert!(parse(&[]).is_err());
        let err = parse(&words(&["speed", "x.lua"])).expect_err("speed is not a mode");
        assert!(err.contains("speed"));
    }
}
