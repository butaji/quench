//! `quench-board --limits`: the physical limits of startup, per program, for quench and its peers.
//!
//! For each program (an empty file, and `print(1)`) and each engine (quench, lua5.4, LuaJIT -joff,
//! and a floor: a static C `int main(){return 0;}`, the cost of starting any process) it measures:
//! * startup instructions: callgrind's total `Ir` of the run (`valgrind --tool=callgrind`);
//! * minor and major page faults, and peak RSS: `wait4` rusage of the process with the lowest wall
//!   time of `--runs` runs; the faults are the pages the process touched;
//! * RSS at exit: quench prints `VmRSS`, `RssAnon` and `RssFile` from `/proc/self/status` on the
//!   `QUENCH_TRACE=limits` line at exit; peers have no such line, so their value is the wait4 peak;
//! * wall startup: the minimum over the runs, in ms;
//! * syscalls: the call count of `strace -c -f`.
//!
//! A metric a tool cannot measure (valgrind or strace missing) is left out with a note.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use super::measure::{Run, run};
use super::limits_report::{json_report, print_table};
use super::{Engine, engines};

pub const QUENCH: usize = 0;
pub const LUA: usize = 1;
pub const LUAJIT: usize = 2;
pub const FLOOR: usize = 3;
pub const ENGINE_NAMES: [&str; 4] = ["quench", "lua5.4", "luajit-joff", "floor"];
pub const PROGRAMS: [&str; 2] = ["empty", "print1"];
const PRINT1_SRC: &str = "print(1)\n";
const FLOOR_SRC: &str = "int main(void) { return 0; }\n";
const FLOOR_NAME: &str = "quench-limits-floor";
const DEFAULT_RUNS: usize = 5;
const LIMIT_TIMEOUT_SECS: u64 = 600;
const TRACE_LINE: &str = "QUENCH_LIMITS ";
const CALLGRIND_LINE: &str = "Collected :";
const STRACE_TOTAL: &str = "total";
const STRACE_CALLS_COL: usize = 3;

/// What one engine on one program measured. `None` means the tool did not produce the number.
#[derive(Clone, Default)]
pub struct Metrics {
    pub ir: Option<u64>,
    pub minflt: u64,
    pub majflt: u64,
    pub peak_rss_kb: u64,
    pub exit_rss_kb: Option<u64>,
    pub exit_anon_kb: Option<u64>,
    pub exit_file_kb: Option<u64>,
    pub wall_ms: Option<f64>,
    pub syscalls: Option<u64>,
    pub notes: Vec<String>,
}

/// Options of `--limits`.
pub struct Options {
    pub runs: usize,
    pub floor: Option<PathBuf>,
    pub json: Option<PathBuf>,
    pub label: String,
}

impl Options {
    pub fn parse(mut argv: impl Iterator<Item = String>) -> Self {
        let mut o = Options { runs: DEFAULT_RUNS, floor: None, json: None, label: "current".to_owned() };
        while let Some(a) = argv.next() {
            match a.as_str() {
                "--runs" => o.runs = argv.next().and_then(|s| s.parse().ok()).unwrap_or(DEFAULT_RUNS).max(1),
                "--floor" => o.floor = argv.next().map(PathBuf::from),
                "--json" => o.json = argv.next().map(PathBuf::from),
                "--label" => o.label = argv.next().unwrap_or_default(),
                _ => {}
            }
        }
        o
    }
}

/// The floor binary: `--floor`, else next to this binary (built there with `cc -static` if absent).
pub fn floor_binary(o: &Options, scratch: &Path) -> Result<PathBuf, String> {
    if let Some(p) = &o.floor {
        return Ok(p.clone());
    }
    let here = std::env::current_exe().map_err(|e| e.to_string())?;
    let bin = here.parent().map_or_else(|| PathBuf::from(FLOOR_NAME), |d| d.join(FLOOR_NAME));
    if bin.exists() {
        return Ok(bin);
    }
    let src = scratch.join("floor.c");
    std::fs::write(&src, FLOOR_SRC).map_err(|e| e.to_string())?;
    let status = Command::new("cc").args(["-static", "-O2"]).arg(&src).arg("-o").arg(&bin).status().map_err(|e| format!("cc: {e}"))?;
    if status.success() { Ok(bin) } else { Err(format!("cc -static failed building {}", bin.display())) }
}

/// Writes the programs under `dir`: an empty file (`: > empty.lua`) and `print(1)`.
pub fn write_programs(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let sources = [("empty", ""), ("print1", PRINT1_SRC)];
    let mut files = Vec::new();
    for (name, src) in sources {
        let path = dir.join(format!("{name}.lua"));
        std::fs::write(&path, src).map_err(|e| format!("{}: {e}", path.display()))?;
        files.push(path);
    }
    Ok(files)
}

/// The engines, in `ENGINE_NAMES` order. Quench also gets `QUENCH_TRACE=limits` for its exit line.
pub fn limit_engines(floor: PathBuf) -> Vec<Engine> {
    let mut all = engines();
    all[QUENCH].env.push(("QUENCH_TRACE", "limits"));
    all.truncate(FLOOR);
    all.push(Engine { program: floor, flags: vec![], env: vec![] });
    all
}

/// `wrap... program flags... file args`, as one command line with the engine's environment.
fn launch(wrap: &[&str], e: &Engine, file: &Path, args: &str) -> Command {
    let argv: Vec<OsString> = wrap
        .iter()
        .map(OsString::from)
        .chain(std::iter::once(e.program.clone().into_os_string()))
        .chain(e.flags.iter().map(OsString::from))
        .chain(std::iter::once(file.as_os_str().to_owned()))
        .chain(args.split_whitespace().map(OsString::from))
        .collect();
    let mut c = Command::new(&argv[0]);
    c.args(&argv[1..]).envs(e.env.iter().copied()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
    c
}

/// Callgrind's total instructions for one run, from its `Collected : N` line.
fn parse_ir(stderr: &str) -> Option<u64> {
    stderr.lines().find(|l| l.contains(CALLGRIND_LINE))?.rsplit(' ').next()?.parse().ok()
}

/// The calls column of strace's `total` row.
fn parse_strace(summary: &str) -> Option<u64> {
    let total = summary.lines().map(|l| l.split_whitespace().collect::<Vec<_>>()).find(|t| t.last() == Some(&STRACE_TOTAL))?;
    total.get(STRACE_CALLS_COL)?.parse().ok()
}

/// The `QUENCH_LIMITS` line: (VmRSS, RssAnon, RssFile) in kB, and nothing if quench did not print it.
fn parse_trace(stderr: &str) -> Option<(u64, u64, u64)> {
    let line = stderr.lines().find(|l| l.starts_with(TRACE_LINE))?;
    let field = |key: &str| line.split_whitespace().find_map(|w| w.strip_prefix(key)?.parse::<u64>().ok());
    Some((field("VmRSS_kb=")?, field("RssAnon_kb=")?, field("RssFile_kb=")?))
}

/// Measures the wall time and rusage of `runs` plain runs; the metrics come from the fastest run.
fn timed(e: &Engine, file: &Path, runs: usize) -> Metrics {
    let mut best: Option<(Duration, Run)> = None;
    let mut m = Metrics::default();
    for _ in 0..runs {
        let r = run(launch(&[], e, file, ""), timeout());
        if !r.ok {
            m.notes.push(format!("run failed: {}", r.note));
            return m;
        }
        if best.as_ref().is_none_or(|(w, _)| r.wall < *w) {
            best = Some((r.wall, r));
        }
    }
    let Some((wall, r)) = best else { return m };
    m.wall_ms = Some(wall.as_secs_f64() * MS_PER_S);
    m.minflt = r.minflt;
    m.majflt = r.majflt;
    m.peak_rss_kb = r.max_rss_kb;
    m.exit_rss_kb = Some(r.max_rss_kb);
    if let Some((rss, anon, file_kb)) = parse_trace(&r.stderr) {
        m.exit_rss_kb = Some(rss);
        m.exit_anon_kb = Some(anon);
        m.exit_file_kb = Some(file_kb);
    } else if e.env.iter().any(|(k, _)| *k == "QUENCH_TRACE") {
        m.notes.push("no QUENCH_LIMITS line".to_owned());
    }
    m
}

const MS_PER_S: f64 = 1000.0;

/// Callgrind `Ir` of one run.
fn instructions(e: &Engine, file: &Path, m: &mut Metrics) {
    let c = launch(&["valgrind", "--tool=callgrind", "--callgrind-out-file=/dev/null"], e, file, "");
    let r = run(c, timeout());
    match parse_ir(&r.stderr) {
        Some(ir) => m.ir = Some(ir),
        None => m.notes.push(format!("no callgrind total ({})", r.note)),
    }
}

/// Syscall count of one run, from `strace -c -f` (its summary goes to a file in `scratch`).
fn syscalls(e: &Engine, file: &Path, scratch: &Path, m: &mut Metrics) {
    let out = scratch.join("strace.txt");
    let out_arg = out.to_string_lossy().into_owned();
    let r = run(launch(&["strace", "-c", "-f", "-o", &out_arg], e, file, ""), timeout());
    match std::fs::read_to_string(&out).ok().and_then(|s| parse_strace(&s)) {
        Some(n) => m.syscalls = Some(n),
        None => m.notes.push(format!("no strace total ({})", r.note)),
    }
}

fn timeout() -> Duration {
    Duration::from_secs(LIMIT_TIMEOUT_SECS)
}

/// All metrics of one engine on one program.
pub fn measure(e: &Engine, file: &Path, o: &Options, scratch: &Path) -> Metrics {
    let mut m = timed(e, file, o.runs);
    instructions(e, file, &mut m);
    syscalls(e, file, scratch, &mut m);
    m
}

/// One program's metrics for every engine, in `ENGINE_NAMES` order.
pub struct Measured {
    pub name: &'static str,
    pub cells: Vec<Metrics>,
}

/// `--limits`: measures every program on every engine, prints the tables and writes `--json`.
pub fn execute(argv: impl Iterator<Item = String>) -> Result<(), String> {
    let o = Options::parse(argv);
    let scratch = std::env::temp_dir().join(format!("quench-limits-{}", std::process::id()));
    std::fs::create_dir_all(&scratch).map_err(|e| e.to_string())?;
    let measured = measure_all(&o, &scratch);
    let _ = std::fs::remove_dir_all(&scratch);
    let (floor, programs) = measured?;
    for m in &programs {
        print_table(m);
    }
    if let Some(path) = &o.json {
        let v = json_report(&o.label, &floor.display().to_string(), o.runs, &programs);
        let text = serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?;
        std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))?;
        println!("\njson written to {}", path.display());
    }
    Ok(())
}

fn measure_all(o: &Options, scratch: &Path) -> Result<(PathBuf, Vec<Measured>), String> {
    let floor = floor_binary(o, scratch)?;
    let files = write_programs(scratch)?;
    let engines = limit_engines(floor.clone());
    let programs = PROGRAMS
        .iter()
        .zip(&files)
        .map(|(name, file)| Measured { name, cells: engines.iter().map(|e| measure(e, file, o, scratch)).collect() })
        .collect();
    Ok((floor, programs))
}
