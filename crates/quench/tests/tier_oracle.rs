//! Interpreter-as-oracle: every program of the corpus (the fixtures, the primitives, the V8 suite) run under each tier must
//! observe what `--no-jit` observes: its output, in order, and its return or thrown error. Every disagreement is shrunk
//! to a minimal program, and all of them are reported together.
use quench_rows::Tier;
use quench_rows::oracle::{Observation, Outcome, Run, RunDyn, Source, differ, shrink};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus};

const V8_SUITE: &str = "quench-bench/js-engine-benchmark/v8-v7";
const PRIMITIVES: &str = "quench-bench/primitives";
const FOOTER: &str = "var n=0; BenchmarkSuite.suites.forEach(function (s) { s.benchmarks.forEach(function (b) { b.Setup(); for (var i = 0; i < 20; i++) b.run(); b.TearDown(); n++; }); }); print(\"ok \" + n);";

/// The guest argument every program runs with: `process.argv`'s last entry, which the primitives read as their `n`. One
/// iteration keeps each primitive's loops running (a primitive's outer iteration is about a million operations).
const ARGUMENT: &str = "1";

/// A `quench` CLI mode: the interpreter (the oracle) and the tiers it is compared against, each selected by its flag.
macro_rules! cli_mode {
    ($($name:ident => $tier:ident, $flag:literal;)*) => {
        $(
            struct $name;

            impl Run for $name {
                const TIER: Tier = Tier::$tier;
                fn run(&self, source: Source<'_>) -> Observation {
                    run_cli($flag, source)
                }
            }
        )*
    };
}

cli_mode! {
    Interpreter => Interp, "--no-jit";
    Routed => Default, "";
    BJit => BJit, "--b-jit";
    UJit => UJit, "--u-jit";
}

/// The AOT compiler: `quench compile` to a binary, which then runs with the same argument.
struct Aot;

impl Run for Aot {
    const TIER: Tier = Tier::Aot;
    fn run(&self, source: Source<'_>) -> Observation {
        run_aot(source)
    }
}

/// The tiers every program is compared under.
fn tiers() -> [&'static dyn RunDyn; 4] {
    [&Routed, &BJit, &UJit, &Aot]
}

/// A program of the corpus: its file (or the V8 bench it came from), its text and its extension.
struct Program {
    path: PathBuf,
    text: String,
    extension: String,
    /// A V8 bench, which the oracle must finish: its last line is `ok N`.
    v8: bool,
}

impl Program {
    fn source(&self) -> Source<'_> {
        Source {
            text: &self.text,
            extension: &self.extension,
        }
    }

    fn from_file(path: PathBuf) -> Self {
        Self {
            text: std::fs::read_to_string(&path).expect("read program"),
            extension: extension_of(&path),
            path,
            v8: false,
        }
    }
}

/// Every program: each `js`, `cjs` or `lua` file under the fixtures, each primitive, and each V8 bench.
fn corpus() -> Vec<Program> {
    let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let fixture_files = files_with_extension(&fixtures, &["js", "cjs", "lua"]);
    let primitive_files = files_with_extension(&repo_path(PRIMITIVES), &["js"]);
    fixture_files
        .into_iter()
        .chain(primitive_files)
        .map(Program::from_file)
        .chain(v8_programs())
        .collect()
}

/// The files directly in `dir` with one of `extensions`, sorted; none when the directory does not exist at run time.
fn files_with_extension(dir: &Path, extensions: &[&str]) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = read_entries(dir)
        .into_iter()
        .map(|entry| entry.path())
        .filter(|path| extensions.contains(&extension_of(path).as_str()))
        .collect();
    paths.sort();
    paths
}

fn read_entries(dir: &Path) -> Vec<std::fs::DirEntry> {
    match std::fs::read_dir(dir) {
        Ok(entries) => entries.map(|entry| entry.expect("directory entry")).collect(),
        Err(error) if error.kind() == ErrorKind::NotFound => Vec::new(),
        Err(error) => panic!("read {}: {error}", dir.display()),
    }
}

/// Each V8 bench, with the harness before it and the footer after it, which runs each benchmark twenty times.
fn v8_programs() -> Vec<Program> {
    let suite = repo_path(V8_SUITE);
    files_with_extension(&suite, &["js"])
        .into_iter()
        .filter(|path| !matches!(path.file_stem().and_then(|stem| stem.to_str()), Some("base" | "run")))
        .map(|path| {
            let harness = std::fs::read_to_string(suite.join("base.js")).expect("read V8 harness");
            let bench = std::fs::read_to_string(&path).expect("read V8 bench");
            Program {
                path,
                text: format!("{harness}{bench}\n{FOOTER}\n"),
                extension: "js".to_owned(),
                v8: true,
            }
        })
        .collect()
}

fn repo_path(relative: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").join(relative)
}

fn extension_of(path: &Path) -> String {
    path.extension().and_then(|ext| ext.to_str()).unwrap_or_default().to_owned()
}

/// Every program agrees with the oracle under every tier. Every failing program is collected, then reported once.
#[test]
fn every_program_matches_oracle() {
    let programs = corpus();
    let failures: Vec<String> = programs.iter().filter_map(check_program).collect();
    assert!(
        failures.is_empty(),
        "{} of {} programs disagree with --no-jit:\n\n{}",
        failures.len(),
        programs.len(),
        failures.join("\n\n")
    );
}

/// The failure report for one program, or none when the oracle finishes it (V8) and every tier agrees with it.
fn check_program(program: &Program) -> Option<String> {
    let source = program.source();
    if program.v8 && !finished(&Interpreter.run(source)) {
        return Some(format!("{}: the oracle did not finish its V8 bench", program.path.display()));
    }
    let differing = differ(&Interpreter, &tiers(), source);
    (!differing.is_empty()).then(|| disagreement_report(program, &differing))
}

/// A V8 bench finishes when its last line is `ok N`.
fn finished(observation: &Observation) -> bool {
    observation
        .output
        .lines()
        .last()
        .and_then(|line| line.strip_prefix("ok "))
        .is_some_and(|count| count.parse::<u64>().is_ok())
}

/// The path, the differing tiers, and the minimal program (by ddmin over its lines) that still differs under them,
/// with what the oracle and each differing tier observe of that minimal program.
fn disagreement_report(program: &Program, differing: &[(Tier, Observation)]) -> String {
    let source = program.source();
    let runs: Vec<&dyn RunDyn> = tiers()
        .into_iter()
        .filter(|run| differing.iter().any(|(tier, _)| *tier == run.tier()))
        .collect();
    let still_differs = |candidate: &str| {
        let candidate = Source { text: candidate, extension: source.extension };
        !differ(&Interpreter, &runs, candidate).is_empty()
    };
    let minimal = shrink(source.text, still_differs);
    let minimal_source = Source { text: &minimal, extension: source.extension };
    let names: Vec<Tier> = runs.iter().map(|run| run.tier()).collect();
    let mut lines = vec![
        format!("{}: tiers {names:?} differ from --no-jit", program.path.display()),
        format!("--no-jit: {:?}", Interpreter.run(minimal_source)),
    ];
    lines.extend(runs.iter().map(|run| format!("{:?}: {:?}", run.tier(), run.run_dyn(minimal_source))));
    lines.push(format!("shrunk source:\n{minimal}"));
    lines.join("\n")
}

/// Runs `source` under `quench` with `flag` (empty for no flag), from a source file named by the mode and the program.
fn run_cli(flag: &str, source: Source<'_>) -> Observation {
    let path = source_path(flag.trim_start_matches('-'), source);
    std::fs::write(&path, source.text).expect("write program");
    let mut command = Command::new(env!("CARGO_BIN_EXE_quench"));
    command
        .args(std::iter::once(flag).filter(|flag| !flag.is_empty()))
        .arg(&path);
    observe(&mut command)
}

/// Compiles `source` with `quench compile` (the profile the compile tests use), then runs the binary. A compile the
/// Jones census refuses is `Refused`; any other compile failure is a `Threw`, a disagreement with the oracle.
fn run_aot(source: Source<'_>) -> Observation {
    let path = source_path("aot", source);
    std::fs::write(&path, source.text).expect("write program");
    let binary = path.with_extension("bin");
    let built = Command::new(env!("CARGO_BIN_EXE_quench"))
        .arg("compile")
        .arg(&path)
        .arg("-o")
        .arg(&binary)
        .args(["--profile", "experiment"])
        .env_remove("NODE_OPTIONS")
        .output()
        .expect("run quench compile");
    let stderr = String::from_utf8_lossy(&built.stderr);
    if !built.status.success() {
        return Observation {
            output: String::new(),
            outcome: compile_failure(&stderr),
        };
    }
    observe(&mut Command::new(binary))
}

/// Runs a prepared command with `ARGUMENT` as its guest argument, and observes its output and exit.
fn observe(command: &mut Command) -> Observation {
    let output = command
        .arg(ARGUMENT)
        .env_remove("NODE_OPTIONS")
        .output()
        .expect("run program");
    Observation {
        output: String::from_utf8_lossy(&output.stdout).into_owned(),
        outcome: outcome(output.status, &String::from_utf8_lossy(&output.stderr)),
    }
}

/// The outcome of a compile that failed: `Refused` with the census's reason, or `Threw` with the first line of stderr.
fn compile_failure(stderr: &str) -> Outcome {
    match stderr.lines().find(|line| line.starts_with("refused:")) {
        Some(reason) => Outcome::Refused(reason.to_owned()),
        None => Outcome::Threw(format!(
            "quench compile: {}",
            stderr.lines().next().unwrap_or_default()
        )),
    }
}

/// The file a program runs from: named by its mode, a hash of its text, and its extension, so concurrent cases never
/// share one and the file loads as its extension says (a `.cjs` fixture is a script, a `.js` one is detected).
fn source_path(label: &str, source: Source<'_>) -> PathBuf {
    let mut hasher = DefaultHasher::new();
    source.text.hash(&mut hasher);
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("tier_oracle");
    std::fs::create_dir_all(&dir).expect("create fixture directory");
    let label = if label.is_empty() { "default" } else { label };
    dir.join(format!("{label}-{:016x}.{}", hasher.finish(), source.extension))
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
