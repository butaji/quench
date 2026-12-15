//! Jones residual inspection: a compiled residual keeps no run-time check, every fact proven at its edge and
//! trusted inside. Each program runs the way `tools/ir-gate.sh` `jones()` runs it, under `--u-jit` and in the
//! default mode, with `QUENCH_TRACE=jones`: every compiled body or region reports its exit edges
//! (`QUENCH_BJIT_EXITS function= kind= head= exits= rows= class= typed=`, `checks_certificate::b_jit_exits`). The
//! `class` is the residual's type (`residual::Exact` or `Exiting`) and `typed` its exit census, derived from that type;
//! `exits` counts the edges the code keeps. The last report of each code stands (a recompile reports the same key). A
//! program must compile something, every installed code must be typed `exact`, and each typed census must equal the
//! edges it keeps. No tolerance: the target is zero.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The V8 v7 suite directory, relative to the repository root.
const V8_DIR: &str = "quench-bench/js-engine-benchmark/v8-v7";

/// The flags of the two modes ir-gate runs each program under: the u-jit, then the default mode (no flag).
const MODES: [&str; 2] = ["--u-jit", ""];

/// A program the census reads.
#[derive(Clone, Copy)]
enum Program {
    /// A file run as it is, its path relative to the repository root.
    File(&'static str),
    /// A V8 v7 bench, built as ir-gate builds it.
    V8(&'static str),
}

macro_rules! residual_suite {
    ($($test:ident => $program:expr),* $(,)?) => {
        $(
            #[test]
            fn $test() {
                assert_residual_is_pure(stringify!($test), $program);
            }
        )*
    };
}

// The primitive fixtures and richards as ir-gate's FIXTURES lists them, then the eight V8 v7 benches.
residual_suite! {
    richards => Program::File("quench-bench/richards-ir.js"),
    p3_mono_call => Program::File("quench-bench/primitives/p3_mono_call.js"),
    p4_poly_dispatch => Program::File("quench-bench/primitives/p4_poly_dispatch.js"),
    p5_fixed_array => Program::File("quench-bench/primitives/p5_fixed_array.js"),
    p1_int_loop => Program::File("quench-bench/primitives/p1_int_loop.js"),
    p2_struct_fields => Program::File("quench-bench/primitives/p2_struct_fields.js"),
    v8_richards => Program::V8("richards"),
    v8_deltablue => Program::V8("deltablue"),
    v8_crypto => Program::V8("crypto"),
    v8_raytrace => Program::V8("raytrace"),
    v8_earley_boyer => Program::V8("earley-boyer"),
    v8_regexp => Program::V8("regexp"),
    v8_splay => Program::V8("splay"),
    v8_navier_stokes => Program::V8("navier-stokes"),
}

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn scratch_dir() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("jones_residual");
    std::fs::create_dir_all(&dir).expect("create scratch directory");
    dir
}

fn program_path(name: &str, program: Program) -> PathBuf {
    match program {
        Program::File(path) => repo_root().join(path),
        Program::V8(bench) => build_v8(name, bench),
    }
}

/// The bench's program as ir-gate builds it: `base.js`, the bench, then the footer that runs each benchmark
/// of the suite 100 times.
fn build_v8(name: &str, bench: &str) -> PathBuf {
    let suite = repo_root().join(V8_DIR);
    let read = |file: &str| std::fs::read(suite.join(file)).expect("read V8 source");
    let footer = "BenchmarkSuite.suites.forEach(function (s) { s.benchmarks.forEach(function (b) { b.Setup(); for (var i = 0; i < 100; i++) b.run(); b.TearDown(); }); });\n";
    let mut source = read("base.js");
    source.extend(read(&format!("{bench}.js")));
    source.extend_from_slice(footer.as_bytes());
    let path = scratch_dir().join(format!("{name}.js"));
    std::fs::write(&path, source).expect("write V8 fixture");
    path
}

/// The distinct census lines one run prints, stdout and stderr together, as ir-gate's awk reads them.
/// Each run gets a fresh `XDG_CACHE_HOME`, and ASLR is off through `setarch -R`.
fn census_lines(name: &str, flag: &str, program: &Path) -> BTreeMap<String, String> {
    let mode = if flag.is_empty() { "default" } else { flag };
    let cache = scratch_dir().join("xdg").join(format!("{name}-{mode}"));
    let _ = std::fs::remove_dir_all(&cache);
    let output = Command::new("setarch")
        .arg("-R")
        .arg(env!("CARGO_BIN_EXE_quench"))
        .args((!flag.is_empty()).then_some(flag))
        .arg(program)
        .arg("2")
        .env_remove("NODE_OPTIONS")
        .env("QUENCH_STARTUP_SNAPSHOT", "off")
        .env("QUENCH_DEV", "sync-compile")
        .env("QUENCH_TRACE", "jones")
        .env("XDG_CACHE_HOME", &cache)
        .output()
        .expect("run quench under setarch -R");
    let text = [output.stdout, output.stderr].concat();
    String::from_utf8_lossy(&text)
        .lines()
        .filter(|line| line.starts_with("QUENCH_BJIT_EXITS"))
        .map(|line| (code_key(line), line.to_owned()))
        .collect()
}

/// The code a report is about: its function, kind and first PC.
fn code_key(line: &str) -> String {
    line.split_whitespace().skip(1).take(3).collect::<Vec<_>>().join(" ")
}

/// The number after `key` in the line's whitespace-separated tokens; `None` when absent or not a number.
fn count(line: &str, key: &str) -> Option<u64> {
    line.split_whitespace()
        .find_map(|token| token.strip_prefix(key)?.parse::<u64>().ok())
}

/// A code is pure when its type is `exact`: the census says it keeps no exit edge. A missing class is not pure.
fn is_pure(line: &str) -> bool {
    line.split_whitespace().any(|token| token == "class=exact")
}

/// Whether the typed census of a code equals the exit edges it keeps; a missing count disagrees.
fn census_agrees(line: &str) -> bool {
    matches!((count(line, "typed="), count(line, "exits=")), (Some(typed), Some(exits)) if typed == exits)
}

fn assert_residual_is_pure(name: &str, program: Program) {
    let path = program_path(name, program);
    for flag in MODES {
        let mode = if flag.is_empty() { "default" } else { flag };
        let lines = census_lines(name, flag, &path);
        assert!(!lines.is_empty(), "{name} under {mode}: no compiled code reported, so nothing was inspected");
        let offending: Vec<&String> = lines.values().filter(|line| !is_pure(line)).collect();
        assert!(
            offending.is_empty(),
            "{name} under {mode}: {} compiled code(s) typed as exiting (exit edges):\n{}",
            offending.len(),
            offending.iter().map(|line| line.as_str()).collect::<Vec<_>>().join("\n")
        );
        let disagreeing: Vec<&String> = lines.values().filter(|line| !census_agrees(line)).collect();
        assert!(
            disagreeing.is_empty(),
            "{name} under {mode}: {} typed census(es) disagree with the exit edges kept:\n{}",
            disagreeing.len(),
            disagreeing.iter().map(|line| line.as_str()).collect::<Vec<_>>().join("\n")
        );
    }
}
