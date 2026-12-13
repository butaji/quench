mod analysis;
#[path = "main/artifacts.rs"]
mod artifacts;
#[path = "main/checkpoint.rs"]
mod checkpoint;
mod contention;
#[path = "main/engines.rs"]
mod engines;
#[path = "main/fixed_work.rs"]
mod fixed_work;
#[path = "main/fixtures.rs"]
mod fixtures;
#[path = "main/host.rs"]
mod host;
mod jetstream;
#[path = "main/measure.rs"]
mod measure;
#[path = "main/options.rs"]
mod options;
#[path = "main/probe.rs"]
mod probe;
#[path = "main/records.rs"]
mod records;
mod residuals;
#[path = "main/stats.rs"]
mod stats;
mod sub_scores;
mod subcommand;
#[path = "main/suite_run.rs"]
mod suite_run;
mod tier_differential;
mod tier_invariant;
use artifacts::*;
use checkpoint::*;
use engines::*;
use fixed_work::*;
use fixtures::*;
use host::*;
use measure::*;
use options::*;
use probe::*;
use records::*;
use stats::*;

use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    ffi::OsString,
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::OnceLock,
    time::{Instant, SystemTime, UNIX_EPOCH},
};
#[cfg(all(unix, not(target_os = "macos")))]
use std::{io::Read, process::Stdio};

const FIXTURES: &[&str] = &[
    "crypto.js",
    "deltablue.js",
    "earley-boyer.js",
    "navier-stokes.js",
    "raytrace.js",
    "regexp.js",
    "richards.js",
    "splay.js",
];
use analysis::{MIN_QUALIFYING_ROUNDS, SELECTIVE_HANDOFF_CONFIG};
const DEFAULT_TIMEOUT_MS: u64 = 300_000;
/// How long one engine run forced to a tier may take (`--residuals`, `--tier-differential`).
const TIER_RUN_TIMEOUT_MS: u64 = 60_000;
/// The development-experiment setting (`quench_runtime::trace::Dev`).
const QUENCH_DEV: &str = "QUENCH_DEV";
/// The only inherited variables; every child process gets exactly these plus its explicit overrides.
const MEASUREMENT_ENV: &[&str] = &["PATH", "HOME"];
/// The directory cargo writes optimized builds to; a quench under test beneath it is a release build.
const RELEASE_DIRECTORY: &str = "release";
/// The warning printed whenever a score bar is computed from a non-release quench.
pub(crate) const NON_RELEASE_WARNING: &str =
    "warning: quench under test is not a release build; score bars are not qualifying";
const FIXED_WORK_REPORT_SCHEMA: u32 = 5;
const SUITE_REPORT_SCHEMA: u32 = 16;
const FIXED_WORK_MEASUREMENT_MODE: &str = "fixed_work_diagnostic";
const FIXED_WORK_MARKER_PREFIX: &str = "__quenchFixedWork:";
const FIXED_WORK_SUITE_COUNT: usize = 1;
const FIXED_WORK_MARKER_COUNT: usize = 1;
const FIXED_WORK_SAMPLE_ORDER_PERIOD: usize = 2;
const HOST_CPU_CONSUMER_LIMIT: usize = 5;
const FIXED_WORK_PLANS: &[FixedWorkPlan] = &[
    FixedWorkPlan {
        fixture: "crypto.js",
        suite: "Crypto",
        benchmark_count: 2,
        iterations_per_benchmark: 4,
    },
    FixedWorkPlan {
        fixture: "deltablue.js",
        suite: "DeltaBlue",
        benchmark_count: 1,
        iterations_per_benchmark: 40,
    },
    FixedWorkPlan {
        fixture: "earley-boyer.js",
        suite: "EarleyBoyer",
        benchmark_count: 2,
        iterations_per_benchmark: 3,
    },
    FixedWorkPlan {
        fixture: "navier-stokes.js",
        suite: "NavierStokes",
        benchmark_count: 1,
        iterations_per_benchmark: 5,
    },
    FixedWorkPlan {
        fixture: "raytrace.js",
        suite: "RayTrace",
        benchmark_count: 1,
        iterations_per_benchmark: 10,
    },
    FixedWorkPlan {
        fixture: "regexp.js",
        suite: "RegExp",
        benchmark_count: 1,
        iterations_per_benchmark: 1,
    },
    FixedWorkPlan {
        fixture: "richards.js",
        suite: "Richards",
        benchmark_count: 1,
        iterations_per_benchmark: 100,
    },
    FixedWorkPlan {
        fixture: "splay.js",
        suite: "Splay",
        benchmark_count: 1,
        iterations_per_benchmark: 300,
    },
];
const RUNNER: &str = r#"
let __quenchBenchSucceeded = true;
const __quenchBenchPrint = typeof console !== "undefined" && typeof console.log === "function"
  ? console.log.bind(console)
  : print;
BenchmarkSuite.RunSuites({
  NotifyResult(name, result) { __quenchBenchPrint("__quenchBenchResult: " + name + ": " + result); },
  NotifyError(name, error) { __quenchBenchSucceeded = false; __quenchBenchPrint("__quenchBenchError: " + name + ": " + error); },
  NotifyScore(score) {
    if (__quenchBenchSucceeded) {
      __quenchBenchPrint("----");
      __quenchBenchPrint("Score: " + score);
    }
  },
});
"#;
const SUITE_DIR: &str = "quench-bench/js-engine-benchmark/v8-v7";
const V8_V7_CORPUS: &str = "quench-bench/js-engine-benchmark";

/// A benchmark suite: its corpus checkout, fixtures, engine invocation and
/// Score line. Every suite shares the matched-round runner and its report.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
enum Suite {
    #[default]
    V8V7,
    JetStream3,
}

/// Whether the benchmark run enables each engine's optimizing compiler.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
enum JitMode {
    NoJit,
    #[default]
    Jit,
}

impl Suite {
    fn parse(name: &str) -> Self {
        match name {
            "v8-v7" => Self::V8V7,
            "jetstream3" => Self::JetStream3,
            _ => usage(&format!("unknown suite: {name}")),
        }
    }

    /// The submodule pinned by the repository.
    fn corpus(self) -> &'static str {
        match self {
            Self::V8V7 => V8_V7_CORPUS,
            Self::JetStream3 => jetstream::SUITE_DIR,
        }
    }

    fn fixtures(self) -> Vec<PathBuf> {
        match self {
            Self::V8V7 => FIXTURES
                .iter()
                .map(|name| Path::new(SUITE_DIR).join(name))
                .collect(),
            Self::JetStream3 => jetstream::fixtures(),
        }
    }

    /// A fixture named on the command line: a file, or a JetStream test.
    fn fixture(self, name: &str) -> PathBuf {
        match self {
            Self::V8V7 => PathBuf::from(name),
            Self::JetStream3 => jetstream::fixture_path(name),
        }
    }

    fn inputs(self) -> Vec<Artifact> {
        match self {
            Self::V8V7 => std::iter::once(Path::new(SUITE_DIR).join("base.js"))
                .chain(FIXTURES.iter().map(|name| Path::new(SUITE_DIR).join(name)))
                .map(|path| artifact(&path))
                .collect(),
            Self::JetStream3 => [
                "cli.js",
                "JetStreamDriver.js",
                "utils/params.js",
                "utils/shell-config.js",
            ]
            .iter()
            .map(|name| artifact(&Path::new(jetstream::SUITE_DIR).join(name)))
            .collect(),
        }
    }

    /// The measured engines, Quench first. QuickJS runs JetStream through its own
    /// prelude (`jetstream-quickjs-prelude.js`), which stands in for the realm API it lacks.
    fn engine_names(self) -> &'static [&'static str] {
        &["quench", "quickjs", "bun", "node"]
    }

    /// Whether a failed run of `engine` marks it unable to run the test rather than
    /// invalidating the fixture. JetStream peers lack host APIs some tests need, which no
    /// capability probe names in advance: QuickJS has no `Intl` or `TextDecoder`, and Node
    /// `--jitless` has no `WebAssembly` in a `vm` realm. Quench failing still invalidates.
    fn failure_is_unsupported(self, engine: &EngineSpec) -> bool {
        self == Self::JetStream3 && !engine.name.starts_with("quench")
    }

    fn fixture_names(self) -> &'static [&'static str] {
        match self {
            Self::V8V7 => FIXTURES,
            Self::JetStream3 => jetstream::FIXTURES,
        }
    }

    /// Writes the runnable sources and returns them with each engine's arguments.
    fn materialize(self, file: &Path) -> Materialized {
        match self {
            Self::V8V7 => {
                let source = materialize(file);
                let arguments = vec![source.clone().into_os_string()];
                Materialized {
                    temporaries: vec![source],
                    arguments,
                    quickjs_arguments: None,
                }
            }
            Self::JetStream3 => {
                let prelude = write_temporary("jetstream3-prelude.js", jetstream::prelude());
                let quickjs_prelude = write_temporary(
                    "jetstream3-quickjs-prelude.js",
                    jetstream::quickjs_prelude(),
                );
                let arguments = jetstream::arguments(file, &prelude);
                let quickjs_arguments = Some(jetstream::arguments(file, &quickjs_prelude));
                Materialized {
                    temporaries: vec![prelude, quickjs_prelude],
                    arguments,
                    quickjs_arguments,
                }
            }
        }
    }

    fn score(self, file: &Path, stdout: &str) -> Option<f64> {
        match self {
            Self::V8V7 => v8_v7_score(stdout),
            Self::JetStream3 => jetstream::score(file, stdout),
        }
    }

    fn semantic_output(self, stdout: &str) -> String {
        match self {
            Self::V8V7 => semantic_output(stdout),
            Self::JetStream3 => jetstream::semantic_output(stdout),
        }
    }

    /// Why `engine` cannot run `file`, when it cannot.
    fn unsupported_reason(self, file: &Path, engine: &EngineSpec) -> Option<String> {
        match self {
            Self::V8V7 => None,
            Self::JetStream3 => (jetstream::requires_webassembly(file) && !engine.webassembly)
                .then(|| "the test is tagged Wasm and the engine has no WebAssembly".to_string()),
        }
    }
}

/// Runs the fixed-work measurement, writing its report to the output or printing it, and exits 1
/// when the measurement is incomplete.
fn run_fixed_work_main(
    options: &Options,
    files: &[PathBuf],
    engines: &[EngineSpec],
    engine_records: Vec<EngineRecord>,
    source_revision: String,
    source_dirty: bool,
) {
    let report = run_fixed_work_report(
        options,
        files,
        engines,
        engine_records,
        source_revision,
        source_dirty,
    );
    let bytes = serde_json::to_vec_pretty(&report).unwrap();
    if let Some(path) = &options.output {
        write_new_report(path, &bytes);
        println!("wrote {}", path.display());
    } else {
        println!("{}", String::from_utf8(bytes).unwrap());
    }
    if !report.complete {
        std::process::exit(1);
    }
}

fn main() {
    let args = env::args().skip(1).collect::<Vec<_>>();
    if let Some(status) = subcommand::run(&args) {
        std::process::exit(status);
    }
    let options = parse_options();
    subcommand::reject_exec_trace();
    let engines = if options.fixed_work && options.quench_peer.is_some() {
        prepare_quench_pair(&options)
    } else {
        prepare_engines(&options)
    };
    let engine_records = engines.iter().map(EngineSpec::record).collect::<Vec<_>>();
    if options.preflight_only {
        println!("{}", serde_json::to_string_pretty(&engine_records).unwrap());
        return;
    }
    let files = selected_fixtures(&options);
    let (source_revision, source_dirty) = source_identity();
    if options.fixed_work {
        run_fixed_work_main(
            &options,
            &files,
            &engines,
            engine_records,
            source_revision,
            source_dirty,
        );
        return;
    }
    print_run_header(&options.quench, &engine_records);
    suite_run::run_suite(
        &options,
        &engines,
        engine_records,
        &files,
        source_revision,
        source_dirty,
    );
}

/// Exit status of a command line that cannot run: a usage or argument error.
const USAGE_EXIT_STATUS: i32 = 2;

fn usage(message: &str) -> ! {
    eprintln!(
        "{message}\nusage: quench-bench <fixture.js>|--all|--fixtures NAME,NAME,... [--suite v8-v7|jetstream3] [--no-jit] [--jit-diagnostics] [--jit-wasm-root ID] [--jit-wasm-root-only] [--jit-wasm-root-first] [--jit-wasm-selective] [--jit-wasm-selective-ab] [--fixed-work] [--tier-invariant [--tier-tolerance FRACTION] [--tier-q-jit]] [--quench PATH] [--quench-peer PATH] [--qjs PATH] [--bun PATH] [--node PATH] [--runs N] [--timeout-ms N] [--checkpoint PATH|--resume PATH] [--out PATH]\n       quench-bench --preflight-only [--suite v8-v7|jetstream3] [--no-jit] [--jit-diagnostics] [--jit-wasm-root ID] [--jit-wasm-root-only] [--jit-wasm-root-first] [--jit-wasm-selective] [--jit-wasm-selective-ab] [engine options]\n       quench-bench --tier-differential --quench PATH [--seed S] [--count N] [--iterations N] [--timeout-ms N] [--out-dir DIR] [--stress-bin PATH [--force-guards N]] [--fixtures DIR]\n       quench-bench --residuals [--quench PATH] [--kernels NAME,NAME,...] [--ratchet PATH] [--update-ratchet] [--timeout-ms N]\n       quench-bench --analyze REPORT [--out JSON]"
    );
    std::process::exit(USAGE_EXIT_STATUS)
}

fn fail(message: &str) -> ! {
    eprintln!("{message}");
    std::process::exit(USAGE_EXIT_STATUS)
}

#[cfg(test)]
#[path = "main/fixture_selection_tests.rs"]
mod fixture_selection_tests;

#[cfg(test)]
#[path = "main/jit_wasm_root_only_tests.rs"]
mod jit_wasm_root_only_tests;

#[cfg(test)]
#[path = "main/jit_wasm_selective_ab_tests.rs"]
mod jit_wasm_selective_ab_tests;

#[cfg(test)]
#[path = "main/fixed_work_tests.rs"]
mod fixed_work_tests;

#[cfg(all(test, unix, not(target_os = "macos")))]
#[path = "main/tests.rs"]
mod tests;
