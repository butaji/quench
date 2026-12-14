//! Interpreter-as-oracle: every program run under a tier must observe what `--no-jit` observes (its output, in order,
//! and its return or thrown error). A disagreement is shrunk to a minimal program per differing tier.
use quench_rows::Tier;
use quench_rows::oracle::{Observation, Outcome, Run, RunDyn, differ, shrink};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::process::{Command, ExitStatus};

const SUITE: &str = "v8-v7";
const FOOTER: &str = "var n=0; BenchmarkSuite.suites.forEach(function (s) { s.benchmarks.forEach(function (b) { b.Setup(); for (var i = 0; i < 20; i++) b.run(); b.TearDown(); n++; }); }); print(\"ok \" + n);";

/// A `quench` CLI mode: the interpreter (the oracle) and the tiers it is compared against, each selected by its flag.
macro_rules! cli_mode {
    ($($name:ident => $tier:ident, $flag:literal;)*) => {
        $(
            struct $name;

            impl Run for $name {
                const TIER: Tier = Tier::$tier;
                fn run(&self, program: &str) -> Observation {
                    run_cli($flag, program)
                }
            }
        )*
    };
}

cli_mode! {
    Interpreter => Interp, "--no-jit";
    BJit => BJit, "--b-jit";
    UJit => UJit, "--u-jit";
}

/// The tiers every case is compared under.
fn tiers() -> [&'static dyn RunDyn; 2] {
    [&BJit, &UJit]
}

macro_rules! oracle_suite {
    ($($test:ident => $bench:literal),* $(,)?) => {
        /// The V8 benchmarks: one fixture per bench file under `quench-bench/js-engine-benchmark/v8-v7`.
        const BENCHES: &[&str] = &[$($bench),*];

        $(
            #[test]
            fn $test() {
                bench_matches_oracle($bench);
            }
        )*
    };
}

oracle_suite! {
    richards => "richards",
    deltablue => "deltablue",
    crypto => "crypto",
    raytrace => "raytrace",
    earley_boyer => "earley-boyer",
    regexp => "regexp",
    splay => "splay",
    navier_stokes => "navier-stokes",
}

fn suite_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../quench-bench/js-engine-benchmark")
        .join(SUITE)
}

fn primitives_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../quench-bench/primitives")
}

#[test]
fn every_suite_bench_is_listed() {
    let mut found: Vec<String> = std::fs::read_dir(suite_dir())
        .expect("read V8 suite")
        .map(|entry| {
            entry
                .expect("suite entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .filter_map(|name| name.strip_suffix(".js").map(str::to_owned))
        .filter(|name| name != "base" && name != "run")
        .collect();
    found.sort();
    let mut listed: Vec<String> = BENCHES.iter().map(|bench| (*bench).to_owned()).collect();
    listed.sort();
    assert_eq!(listed, found);
}

/// The bench's program: the V8 harness, the bench, then the footer that runs each benchmark twenty times.
fn fixture(bench: &str) -> String {
    let read =
        |name: &str| std::fs::read_to_string(suite_dir().join(name)).expect("read V8 fixture");
    format!("{}{}\n{FOOTER}\n", read("base.js"), read(&format!("{bench}.js")))
}

/// A V8 bench must finish under the oracle (its last line is `ok N`), then every tier must agree with it.
fn bench_matches_oracle(bench: &str) {
    let program = fixture(bench);
    let oracle = Interpreter.run(&program);
    let last_line = oracle.output.lines().last().unwrap_or_default();
    assert!(
        last_line.starts_with("ok ") && last_line[3..].parse::<u64>().is_ok(),
        "{bench}: the oracle did not finish: {last_line:?} ({:?})",
        oracle.outcome
    );
    assert_tiers_match_oracle(&program);
}

/// Every `.js` file under `quench-bench/primitives` must agree with the oracle under each tier.
#[test]
fn primitives_match_oracle() {
    let mut failures = Vec::new();
    for entry in std::fs::read_dir(primitives_dir()).expect("read primitives") {
        let path = entry.expect("primitive entry").path();
        if path.extension().is_some_and(|ext| ext == "js") {
            let program = std::fs::read_to_string(&path).expect("read primitive");
            let reports = disagreements(&program);
            if !reports.is_empty() {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                failures.push(format!("{name}:\n{}", reports.join("\n")));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

fn assert_tiers_match_oracle(program: &str) {
    let reports = disagreements(program);
    assert!(reports.is_empty(), "{}", reports.join("\n"));
}

/// One report per tier whose observation differs from the oracle's, each with its minimal program.
fn disagreements(program: &str) -> Vec<String> {
    let tiers = tiers();
    differ(&Interpreter, &tiers, program)
        .iter()
        .map(|(tier, _)| shrunk_report(program, &tiers, *tier))
        .collect()
}

/// The minimal program under which `tier` still differs from the oracle, with what each observed of it.
fn shrunk_report(program: &str, tiers: &[&dyn RunDyn], tier: Tier) -> String {
    let run = tiers.iter().copied().find(|run| run.tier() == tier).expect("a listed tier");
    let differs = |candidate: &str| !differ(&Interpreter, &[run], candidate).is_empty();
    let minimal = shrink(program, differs);
    format!(
        "{tier:?} differs from --no-jit; minimal program:\n{minimal}\n--no-jit: {:?}\n{tier:?}: {:?}",
        Interpreter.run(&minimal),
        run.run_dyn(&minimal)
    )
}

/// Runs `program` under `quench` with `flag` (empty for no flag), from a source file named by the mode and the program.
fn run_cli(flag: &str, program: &str) -> Observation {
    let path = source_path(flag.trim_start_matches('-'), program);
    std::fs::write(&path, program).expect("write program");
    let output = Command::new(env!("CARGO_BIN_EXE_quench"))
        .args(std::iter::once(flag).filter(|flag| !flag.is_empty()))
        .arg(&path)
        .env_remove("NODE_OPTIONS")
        .output()
        .expect("run quench");
    Observation {
        output: String::from_utf8_lossy(&output.stdout).into_owned(),
        outcome: outcome(output.status, &String::from_utf8_lossy(&output.stderr)),
    }
}

/// The file a program runs from: named by its mode and a hash of its text, so concurrent cases never share one.
fn source_path(label: &str, program: &str) -> PathBuf {
    let mut hasher = DefaultHasher::new();
    program.hash(&mut hasher);
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("tier_oracle");
    std::fs::create_dir_all(&dir).expect("create fixture directory");
    let label = if label.is_empty() { "default" } else { label };
    dir.join(format!("{label}-{:016x}.js", hasher.finish()))
}

/// A successful exit returns its status; otherwise the first unindented `Error` line of stderr is the thrown error.
fn outcome(status: ExitStatus, stderr: &str) -> Outcome {
    if status.success() {
        return Outcome::Returned(status.to_string());
    }
    let thrown = stderr
        .lines()
        .find(|line| !line.starts_with(char::is_whitespace) && line.contains("Error"));
    Outcome::Threw(thrown.map_or_else(|| status.to_string(), str::to_owned))
}
