//! Drives the upstream HTTP benchmark: verifies the suite, preflights each runtime, then
//! measures every target round by round, rewriting the report after each sample.

use super::*;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    env,
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
};

/// What one benchmark run measures, and where it writes.
struct Benchmark<'a> {
    suite: &'a Path,
    out: &'a Path,
    mode: Mode,
    seconds: u64,
    bun: &'a str,
    load: &'a Path,
    engines: &'a BTreeMap<&'static str, Value>,
}

pub(super) fn run() -> Result<()> {
    let Some(options) = parse_options(env::args().skip(1))? else {
        return Ok(());
    };
    let suite = verified_suite(required_option(&options, "--suite")?)?;
    let out = create_output_dir(required_option(&options, "--out")?)?;
    let (seconds, rounds) = load_settings(&options)?;
    let mode = Mode::parse(option_or(&options, "--mode", "nojit"))?;
    let targets = benchmark_targets(&options);
    let engines = preflight_engines(&options, &targets, mode, &suite)?;
    let load = executable(option_or(&options, "--bombardier", "bombardier"))?;
    let runner = env::current_exe()?;
    let mut report = report_header(&runner, &load, &suite, mode, seconds, rounds, &engines)?;
    let bench = Benchmark {
        suite: &suite,
        out: &out,
        mode,
        seconds,
        bun: option_or(&options, "--bun", "bun"),
        load: &load,
        engines: &engines,
    };
    let complete = run_rounds(&bench, &mut report, &targets, rounds)?;
    report["complete"] = json!(complete);
    let mut final_file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(out.join("final.json"))?;
    final_file.write_all(&serde_json::to_vec_pretty(&report)?)?;
    if !complete {
        return Err("incomplete benchmark: see retained report".into());
    }
    Ok(())
}

fn parse_options(
    mut args: impl Iterator<Item = String>,
) -> Result<Option<BTreeMap<String, String>>> {
    let mut options = BTreeMap::new();
    while let Some(key) = args.next() {
        if key == "--help" {
            println!(
                "web --suite PATH --out NEW_DIRECTORY --quench PATH [--node node] [--bun bun] [--bombardier bombardier] [--targets {DEFAULT_TARGETS}] [--seconds 10] [--rounds 3] [--verify-only]"
            );
            return Ok(None);
        }
        if key == "--verify-only" {
            options.insert(key, "true".into());
            continue;
        }
        if ![
            "--suite",
            "--out",
            "--quench",
            "--node",
            "--bun",
            "--bombardier",
            "--targets",
            "--seconds",
            "--rounds",
            "--mode",
        ]
        .contains(&key.as_str())
        {
            return Err(format!("unknown option {key}").into());
        }
        options.insert(key, args.next().ok_or("missing option value")?);
    }
    Ok(Some(options))
}

fn required_option<'a>(options: &'a BTreeMap<String, String>, key: &str) -> Result<&'a str> {
    options
        .get(key)
        .map(String::as_str)
        .ok_or_else(|| format!("missing {key}").into())
}

fn option_or<'a>(options: &'a BTreeMap<String, String>, key: &str, default: &'a str) -> &'a str {
    options.get(key).map(String::as_str).unwrap_or(default)
}

/// The canonical suite directory, checked to be the pinned upstream revision with no
/// tracked changes.
fn verified_suite(path: &str) -> Result<PathBuf> {
    let suite = fs::canonicalize(path)?;
    if output("git", &["rev-parse", "HEAD"], &suite, &[])?.trim() != UPSTREAM {
        return Err("wrong upstream revision".into());
    }
    if !output(
        "git",
        &["status", "--porcelain", "--untracked-files=no"],
        &suite,
        &[],
    )?
    .trim()
    .is_empty()
    {
        return Err("upstream tracked files modified".into());
    }
    Ok(suite)
}

/// Creates the output directory, which must be new.
fn create_output_dir(path: &str) -> Result<PathBuf> {
    let out = PathBuf::from(path);
    fs::create_dir(&out)?;
    Ok(fs::canonicalize(out)?)
}

/// The rounds and seconds per workload; `--verify-only` measures nothing (zero seconds).
fn load_settings(options: &BTreeMap<String, String>) -> Result<(u64, usize)> {
    let mut seconds: u64 = option_or(options, "--seconds", "10").parse()?;
    let rounds: usize = option_or(options, "--rounds", "3").parse()?;
    if seconds == 0 || seconds > MAX_LOAD_SECS || rounds == 0 {
        return Err(
            "seconds must be 1..120 (command timeout is 180s), rounds must be positive".into(),
        );
    }
    if options.contains_key("--verify-only") {
        seconds = 0;
    }
    Ok((seconds, rounds))
}

fn benchmark_targets(options: &BTreeMap<String, String>) -> Vec<&str> {
    option_or(options, "--targets", DEFAULT_TARGETS)
        .split(',')
        .collect()
}

/// Each runtime that a target names, with its binary's identity and proof of its mode.
fn preflight_engines(
    options: &BTreeMap<String, String>,
    targets: &[&str],
    mode: Mode,
    suite: &Path,
) -> Result<BTreeMap<&'static str, Value>> {
    let mut engines = BTreeMap::new();
    for runtime in ["quench", "node", "bun"] {
        if !targets
            .iter()
            .any(|t| t.starts_with(&format!("{runtime}/")))
        {
            continue;
        }
        let key = format!("--{runtime}");
        let name = if runtime == "quench" {
            required_option(options, &key)?
        } else {
            option_or(options, &key, runtime)
        };
        let identity = engine_identity(name, runtime, mode, suite);
        engines.insert(
            runtime,
            match identity {
                Ok(v) => v,
                Err(e) => json!({"error":e.to_string()}),
            },
        );
    }
    Ok(engines)
}

fn engine_identity(name: &str, runtime: &str, mode: Mode, suite: &Path) -> Result<Value> {
    let binary = executable(name)?;
    let bin = binary.to_str().ok_or("binary path not UTF8")?;
    let version = output(bin, &["--version"], suite, &[])?;
    let proof = mode.proof(runtime, bin, suite)?;
    Ok(
        json!({"binary":binary,"sha256":hash(&binary)?,"version":version,"jit_proof":proof,"server_args":mode.server_args(runtime),"server_env":mode.server_env(runtime).iter().copied().collect::<BTreeMap<_, _>>()}),
    )
}

fn report_header(
    runner: &Path,
    load: &Path,
    suite: &Path,
    mode: Mode,
    seconds: u64,
    rounds: usize,
    engines: &BTreeMap<&str, Value>,
) -> Result<Value> {
    Ok(
        json!({"runner":{"binary":runner,"sha256":hash(runner)?},"verification_only":seconds==0,"upstream":UPSTREAM,"source":output("git", &["rev-parse","HEAD"], Path::new("."), &[])?,"source_status":output("git", &["status","--porcelain","--untracked-files=no"], Path::new("."), &[])?,"host":output("uname", &["-a"],Path::new("."),&[])?,"toolchain":output("rustc", &["--version"],Path::new("."),&[])?,"upstream_lock_sha256":hash(&suite.join("bun.lockb"))?,"cpu_limits":fs::read_to_string("/sys/fs/cgroup/cpu.max").ok(),"memory_limit":fs::read_to_string("/sys/fs/cgroup/memory.max").ok(),"load_generator":{"binary":load,"sha256":hash(load)?,"version":output(load.to_str().unwrap(), &["--version"], suite, &[])?},"mode":mode.name(),"seconds":seconds,"rounds":rounds,"engines":engines,"samples":[],"complete":false}),
    )
}

/// Measures every target in every round, appending each row to `report` and rewriting
/// `report.json`; returns whether every row was valid.
fn run_rounds(
    bench: &Benchmark<'_>,
    report: &mut Value,
    targets: &[&str],
    rounds: usize,
) -> Result<bool> {
    let mut complete = true;
    for round in 0..rounds {
        for offset in 0..targets.len() {
            let target = targets[(round + offset) % targets.len()];
            let (valid, row) = target_row(bench, round, target);
            complete &= valid;
            println!("{target} round {round}: {}", row["valid"]);
            report["samples"].as_array_mut().unwrap().push(row);
            fs::write(
                bench.out.join("report.json"),
                serde_json::to_vec_pretty(&*report)?,
            )?;
        }
    }
    Ok(complete)
}

fn target_row(bench: &Benchmark<'_>, round: usize, target: &str) -> (bool, Value) {
    match measure_target(bench, round, target) {
        Ok(measured) => {
            let valid = measured["result"]["valid"] == true;
            (
                valid,
                json!({"target":target,"round":round,"valid":valid,"sample":measured}),
            )
        }
        Err(error) => (
            false,
            json!({"target":target,"round":round,"valid":false,"error":error.to_string()}),
        ),
    }
}

fn measure_target(bench: &Benchmark<'_>, round: usize, target: &str) -> Result<Value> {
    let (runtime, framework) = target
        .split_once('/')
        .ok_or("target must be runtime/framework")?;
    if !["node", "bun", "quench"].contains(&runtime)
        || framework.contains('/')
        || framework.contains("..")
    {
        return Err("unsupported target".into());
    }
    let identity = bench
        .engines
        .get(runtime)
        .ok_or("runtime not preflighted")?;
    let binary = identity["binary"]
        .as_str()
        .ok_or("runtime unavailable; see engines")?;
    let source_runtime = if runtime == "quench" { "node" } else { runtime };
    let build_target = format!("{source_runtime}/{framework}");
    build_framework(bench, &build_target)?;
    let entry = bench.suite.join(format!("dist/{build_target}/index.js"));
    let dir = bench
        .out
        .join(format!("round-{round}-{}", target.replace('/', "-")));
    let result = sample(
        bench.suite,
        &dir,
        binary,
        runtime,
        bench.mode,
        &entry,
        bench.load.to_str().unwrap(),
        bench.seconds,
    )?;
    Ok(json!({"result":result,"entry_sha256":hash(&entry)?}))
}

fn build_framework(bench: &Benchmark<'_>, build_target: &str) -> Result<()> {
    output(
        bench.bun,
        &["scripts/build-framework.ts", build_target],
        bench.suite,
        &[],
    )?;
    Ok(())
}
