//! Interpreter-as-oracle: every V8 fixture run under each tier must print what `--no-jit` prints, with the same exit status.
use quench_rows::Tier;
use std::path::PathBuf;
use std::process::{Command, Output};

const BASE: &str = "base.js";
const SUITE: &str = "v8-v7";
const FOOTER: &str = "var n=0; BenchmarkSuite.suites.forEach(function (s) { s.benchmarks.forEach(function (b) { b.Setup(); for (var i = 0; i < 20; i++) b.run(); b.TearDown(); n++; }); }); print(\"ok \" + n);";

/// The tiers compared against the oracle, with the flag that selects each; `None` is the default mode.
const TIERS: [(Option<Tier>, &str); 3] = [
    (None, ""),
    (Some(Tier::BJit), "--b-jit"),
    (Some(Tier::UJit), "--u-jit"),
];

macro_rules! oracle_suite {
    ($($test:ident => $bench:literal),* $(,)?) => {
        /// The V8 benchmarks: one fixture per bench file under `quench-bench/js-engine-benchmark/v8-v7`.
        const BENCHES: &[&str] = &[$($bench),*];

        $(
            #[test]
            fn $test() {
                assert_tiers_match_oracle($bench);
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
    format!("{}{}\n{FOOTER}\n", read(BASE), read(&format!("{bench}.js")))
}

fn fixture_path(bench: &str) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("tier_oracle")
        .join(format!("{bench}.js"));
    std::fs::create_dir_all(path.parent().expect("fixture directory"))
        .expect("create fixture directory");
    std::fs::write(&path, fixture(bench)).expect("write fixture");
    path
}

fn run(flag: &str, path: &std::path::Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_quench"))
        .args(std::iter::once(flag).filter(|flag| !flag.is_empty()))
        .arg(path)
        .env_remove("NODE_OPTIONS")
        .output()
        .expect("run quench")
}

fn assert_tiers_match_oracle(bench: &str) {
    let path = fixture_path(bench);
    let oracle = run("--no-jit", &path);
    let last_line = String::from_utf8_lossy(&oracle.stdout)
        .lines()
        .last()
        .unwrap_or_default()
        .to_owned();
    assert!(
        last_line.starts_with("ok ") && last_line[3..].parse::<u64>().is_ok(),
        "{bench}: the oracle did not finish: {last_line:?}\n{}",
        String::from_utf8_lossy(&oracle.stderr)
    );
    for (tier, flag) in TIERS {
        let mode = tier.map_or_else(|| "default".to_owned(), |tier| format!("{tier:?}"));
        let actual = run(flag, &path);
        assert_eq!(
            actual.stdout,
            oracle.stdout,
            "{bench} under {mode} ({flag:?}): stdout differs from --no-jit\n{}",
            String::from_utf8_lossy(&actual.stderr)
        );
        assert_eq!(
            actual.status, oracle.status,
            "{bench} under {mode} ({flag:?}): exit status differs from --no-jit"
        );
    }
}
