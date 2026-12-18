//! `quench-board --gate [all]`: the correctness gate. Every AWFY Lua benchmark runs at its small
//! verified size in each gated mode, on a library cache of its own (built by the first run), and
//! passes when it exits 0 and prints its `ok` line. The fast modes are the ones optimized (words
//! and direct); `all` adds the reference modes (term eval and the term-path partial evaluator).
//! Benchmarks run in parallel. Exit status 1 when any cell fails.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use super::measure::run;
use super::{STARTUP_ARGS, STARTUP_VERIFIED, awfy_files, sized};

/// A gated mode: its name and the environment that selects it.
struct Mode {
    name: &'static str,
    env: &'static [(&'static str, &'static str)],
}

const WORDS: (&str, &str) = ("QUENCH_CORE_WORDS", "1");
const FAST: [Mode; 2] = [Mode { name: "words", env: &[WORDS] }, Mode { name: "direct", env: &[WORDS, ("QUENCH_DEV", "direct")] }];
const REFERENCE: [Mode; 2] = [Mode { name: "eval", env: &[] }, Mode { name: "pe-terms", env: &[("QUENCH_CORE_PE", "1")] }];
const CELL_TIMEOUT: Duration = Duration::from_secs(300);
const CACHE_DIR: &str = "quench-gate-cache";
const OK_MARK: &str = " ok ";

/// One cell: a benchmark in a mode, passed or the reason it failed.
fn cell(quench: &Path, cache: &Path, file: &Path, mode: &Mode) -> Result<(), String> {
    let mut c = Command::new(quench);
    c.arg(file).args(sized(file, STARTUP_VERIFIED).unwrap_or(STARTUP_ARGS).split_whitespace());
    c.envs(mode.env.iter().copied()).env("XDG_CACHE_HOME", cache);
    c.stdout(Stdio::piped()).stderr(Stdio::piped());
    let r = run(c, CELL_TIMEOUT);
    if r.ok && r.stdout.contains(OK_MARK) { Ok(()) } else { Err(if r.note.is_empty() { "no ok line".to_owned() } else { r.note }) }
}

/// The row of one benchmark: a result per mode.
fn row(quench: &Path, cache: &Path, file: &Path, modes: &[&Mode]) -> Vec<Result<(), String>> {
    modes.iter().map(|m| cell(quench, cache, file, m)).collect()
}

/// Runs the gate; `all` adds the reference modes. Returns whether every cell passed.
pub fn execute(all: bool, quench: &Path) -> bool {
    let modes: Vec<&Mode> = FAST.iter().chain(if all { &REFERENCE[..] } else { &[] }).collect();
    let cache: PathBuf = std::env::temp_dir().join(format!("{CACHE_DIR}-{}", std::process::id()));
    let files = awfy_files();
    let started = Instant::now();
    // The first run builds the library cache; the rest read it.
    if let Some(f) = files.first() {
        let _ = cell(quench, &cache, f, modes[0]);
    }
    let rows: Vec<Vec<Result<(), String>>> = std::thread::scope(|s| {
        let handles: Vec<_> = files.iter().map(|f| s.spawn(|| row(quench, &cache, f, &modes))).collect();
        handles.into_iter().map(|h| h.join().unwrap_or_default()).collect()
    });
    let _ = std::fs::remove_dir_all(&cache);
    report(&files, &modes, &rows, started.elapsed())
}

fn report(files: &[PathBuf], modes: &[&Mode], rows: &[Vec<Result<(), String>>], took: Duration) -> bool {
    let header: Vec<String> = modes.iter().map(|m| format!("{:<9}", m.name)).collect();
    println!("{:<11} {}", "gate", header.join(" "));
    let mut failed = 0;
    for (file, cells) in files.iter().zip(rows) {
        let name = file.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let marks: Vec<String> = cells.iter().map(|c| format!("{:<9}", if c.is_ok() { "ok" } else { "FAIL" })).collect();
        println!("{name:<11} {}", marks.join(" "));
        for (m, c) in modes.iter().zip(cells) {
            if let Err(why) = c {
                failed += 1;
                println!("  {name} {}: {why}", m.name);
            }
        }
    }
    let total = files.len() * modes.len();
    println!("gate: {}/{total} pass ({:.1} s)", total - failed, took.as_secs_f64());
    failed == 0
}
