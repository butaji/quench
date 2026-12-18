//! `quench-board`: one-command feedback on startup, memory and speed of Lua programs on the
//! new core (no JIT) against lua5.4 and LuaJIT -joff, with PASS/FAIL against the bars.
//!
//! `quench-board [--args "1 20 1"] [--timeout SECS] [FILE.lua ...]`
//! With no files it runs every AWFY Lua benchmark in `quench-bench/lua/awfy`. For each program:
//! * startup: wall time of a `1 1 1` run (load, specialize and one tiny iteration), every engine;
//! * memory: peak RSS of the measured run; time: wall time of the measured run (`--args`, else
//!   `1 20 1`, or a size the benchmark verifies: `VERIFIED_ARGS`).
//!
//! `quench-board --gate [all]` runs the correctness gate (`gate.rs`).
//!
//! `quench-board --limits [--json FILE] [--runs N] [--floor BIN] [--label NAME]` instead measures the
//! physical limits of startup and RSS per program (an empty file and `print(1)`) against the floor
//! binary and the best peer: callgrind instructions, page faults, RSS at exit, wall time and
//! syscalls. See `limits.rs`.
//!
//! `quench-board --ab BASE_BIN NEW_BIN [benches...]` runs two quench builds on the same benchmarks
//! and prints NEW over BASE (startup, RSS, time) with the bars against the best peer. See `ab.rs`.
//!
//! Bars against the best peer: startup <= 0.75x, memory <= 0.75x, speed >= 2.0x. A run counts
//! when it exits 0 and prints the AWFY success line (`... ok N`).
//! Quench is the `quench-lua-core` next to this binary, run on words; the environment passes
//! through, so `QUENCH_DEV=qc-live` checks QuenchCode edits with no rebuild. Peers come from
//! `QUENCH_LUA` and `QUENCH_LUAJIT` (default `lua5.4` and `luajit` on PATH).

use quench_core::trace::MS;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

mod ab;
mod gate;
mod limits;
mod limits_report;
mod measure;
use measure::{Run, run};

const STARTUP_BAR: f64 = 0.75;
const MEMORY_BAR: f64 = 0.75;
const SPEED_BAR: f64 = 2.0;
const DEFAULT_ARGS: &str = "1 20 1";
/// Measured-run arguments for benchmarks that verify their result only at given sizes.
const VERIFIED_ARGS: &[(&str, &str)] = &[("mandelbrot", "1 30 1"), ("nbody", "20 1 1"), ("cd", "1 10 1"), ("havlak", "1 15 1")];
const STARTUP_ARGS: &str = "1 1 1";
/// Startup-run arguments for benchmarks that do not verify at size 1.
const STARTUP_VERIFIED: &[(&str, &str)] = &[("cd", "1 2 1")];
const DEFAULT_TIMEOUT_SECS: u64 = 120;
const EXIT_FAILURE: i32 = 1;
const EXIT_USAGE: i32 = 2;
const LIMITS_FLAG: &str = "--limits";
const GATE_FLAG: &str = "--gate";
const GATE_ALL: &str = "all";
const AB_FLAG: &str = "--ab";

struct Options {
    args: Option<String>,
    timeout: Duration,
    files: Vec<PathBuf>,
}

fn options() -> Options {
    let mut o = default_options();
    let mut argv = std::env::args().skip(1);
    while let Some(a) = argv.next() {
        match a.as_str() {
            "--args" => o.args = argv.next(),
            "--timeout" => o.timeout = Duration::from_secs(argv.next().and_then(|s| s.parse().ok()).unwrap_or(DEFAULT_TIMEOUT_SECS)),
            _ => o.files.push(a.into()),
        }
    }
    if o.files.is_empty() {
        o.files = awfy_files();
    }
    o
}

/// The AWFY Lua benchmarks of the repository.
fn awfy_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../quench-bench/lua/awfy")
}

fn awfy_files() -> Vec<PathBuf> {
    let dir = awfy_dir();
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir).map(|d| d.filter_map(|e| e.ok().map(|e| e.path())).collect()).unwrap_or_default();
    files.retain(|p| p.extension().is_some_and(|e| e == "lua"));
    files.sort();
    files
}

/// An engine: a name and the command that runs a Lua file with benchmark arguments.
struct Engine {
    program: PathBuf,
    flags: Vec<&'static str>,
    env: Vec<(&'static str, &'static str)>,
}

impl Engine {
    fn command(&self, file: &Path, args: &str) -> Command {
        let mut c = Command::new(&self.program);
        c.args(&self.flags).arg(file).args(args.split_whitespace()).envs(self.env.iter().copied());
        c.stdout(Stdio::piped()).stderr(Stdio::piped());
        c
    }
}

/// The options of a run with no flags: the default timeout and the benchmarks' own sizes.
fn default_options() -> Options {
    Options { args: None, timeout: Duration::from_secs(DEFAULT_TIMEOUT_SECS), files: Vec::new() }
}

fn engines() -> Vec<Engine> {
    let quench = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("quench-lua-core"))).unwrap_or_else(|| "quench-lua-core".into());
    let peer = |var: &str, default: &str| std::env::var_os(var).map_or_else(|| default.into(), PathBuf::from);
    vec![
        Engine { program: quench, flags: vec![], env: vec![("QUENCH_CORE_WORDS", "1")] },
        Engine { program: peer("QUENCH_LUA", "lua5.4"), flags: vec![], env: vec![] },
        Engine { program: peer("QUENCH_LUAJIT", "luajit"), flags: vec!["-joff"], env: vec![] },
    ]
}

/// One engine on one program: startup run and measured run.
struct Result2 {
    startup: Run,
    measured: Run,
}

fn measure_engine(e: &Engine, file: &Path, o: &Options) -> Result2 {
    let check = |r: Run| if r.stdout.contains(" ok ") { r } else { Run { ok: false, ..r } };
    let startup_args = sized(file, STARTUP_VERIFIED).unwrap_or(STARTUP_ARGS);
    let startup = check(run(e.command(file, startup_args), o.timeout));
    let measured = check(run(e.command(file, &measured_args(o, file)), o.timeout));
    Result2 { startup, measured }
}

/// The arguments `table` gives the benchmark `file`, if any.
fn sized(file: &Path, table: &'static [(&str, &str)]) -> Option<&'static str> {
    let stem = file.file_stem()?.to_str()?;
    table.iter().find(|(b, _)| *b == stem).map(|(_, a)| *a)
}

/// `--args`, else the benchmark's verified size, else `DEFAULT_ARGS`.
fn measured_args(o: &Options, file: &Path) -> String {
    o.args.clone().unwrap_or_else(|| sized(file, VERIFIED_ARGS).unwrap_or(DEFAULT_ARGS).to_owned())
}

fn verdict(pass: bool) -> &'static str {
    if pass { "PASS" } else { "FAIL" }
}

/// The best (least) peer value of `f` among runs that succeeded.
fn best(peers: &[Result2], f: impl Fn(&Result2) -> Option<f64>) -> Option<f64> {
    peers.iter().filter_map(f).min_by(f64::total_cmp)
}

fn row(name: &str, q: &Result2, peers: &[Result2]) -> bool {
    let startup = |r: &Result2| r.startup.ok.then_some(r.startup.wall.as_secs_f64());
    let rss = |r: &Result2| r.measured.ok.then_some(r.measured.max_rss_kb as f64);
    let time = |r: &Result2| r.measured.ok.then_some(r.measured.wall.as_secs_f64());
    let (Some(qs), Some(qm), Some(qt)) = (startup(q), rss(q), time(q)) else {
        println!("{name:<11} quench FAILED: startup run: {} | measured run: {}", q.startup.note, q.measured.note);
        return false;
    };
    let (bs, bm, bt) = (best(peers, startup).unwrap_or(f64::NAN), best(peers, rss).unwrap_or(f64::NAN), best(peers, time).unwrap_or(f64::NAN));
    let (rs, rm, sp) = (qs / bs, qm / bm, bt / qt);
    let pass = rs <= STARTUP_BAR && rm <= MEMORY_BAR && sp >= SPEED_BAR;
    println!(
        "{name:<11} {:>8.1} {:>7.1} {:>6.2}x {} | {:>7.1} {:>6.1} {:>6.2}x {} | {:>8.3} {:>7.3} {:>7.3}x {} | {}",
        qs * MS, bs * MS, rs, verdict(rs <= STARTUP_BAR),
        qm / KB, bm / KB, rm, verdict(rm <= MEMORY_BAR),
        qt, bt, sp, verdict(sp >= SPEED_BAR),
        verdict(pass)
    );
    pass
}

const KB: f64 = 1024.0;

/// The exit status of a subcommand (`--ab`, `--gate`, `--limits`), or `None` for the board itself.
fn subcommand() -> Option<i32> {
    let argv: Vec<String> = std::env::args().collect();
    let at = |flag: &str| argv.iter().position(|a| a == flag);
    if let Some(i) = at(AB_FLAG) {
        return Some(match ab::parse(&argv[i + 1..]) {
            Ok(args) if ab::run(&args, &default_options()) => 0,
            Ok(_) => EXIT_FAILURE,
            Err(e) => {
                eprintln!("quench-board --ab: {e}");
                EXIT_USAGE
            }
        });
    }
    if let Some(i) = at(GATE_FLAG) {
        let all = argv.get(i + 1).is_some_and(|a| a == GATE_ALL);
        return Some(if gate::execute(all, &engines().swap_remove(0).program) { 0 } else { EXIT_FAILURE });
    }
    at(LIMITS_FLAG).map(|_| match limits::execute(argv.iter().skip(1).filter(|a| *a != LIMITS_FLAG).cloned()) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("quench-board --limits: {e}");
            EXIT_FAILURE
        }
    })
}

fn main() {
    if let Some(code) = subcommand() {
        std::process::exit(code);
    }
    let o = options();
    let engines = engines();
    println!("args {}; bars: startup <= {STARTUP_BAR}x, RSS <= {MEMORY_BAR}x, speed >= {SPEED_BAR}x of the best of lua5.4 / luajit -joff", o.args.as_deref().unwrap_or("per benchmark (default 1 20 1)"));
    println!("{:<11} {:>8} {:>7} {:>7}      | {:>7} {:>6} {:>7}      | {:>8} {:>7} {:>8}      |", "program", "start ms", "best", "ratio", "RSS MB", "best", "ratio", "time s", "best", "speedup");
    let started = Instant::now();
    let mut passed = 0;
    for file in &o.files {
        let name = file.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let results: Vec<Result2> = engines.iter().map(|e| measure_engine(e, file, &o)).collect();
        if row(&name, &results[0], &results[1..]) {
            passed += 1;
        }
    }
    println!("{passed}/{} pass all three bars ({:.1} s)", o.files.len(), started.elapsed().as_secs_f64());
    if passed < o.files.len() {
        std::process::exit(EXIT_FAILURE);
    }
}
