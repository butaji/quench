//! Run real Node.js `test/parallel` fixtures from the `tests/node`
//! submodule through the host.
//!
//! Default mode runs the manifest (one test file name per line, `#`
//! comments allowed) and fails if any listed test regresses. An inline
//! `profile=NAME` comment selects a reviewed subset with `--profile NAME`.
//! `--triage` sweeps the whole `parallel/` directory and prints the
//! tests that pass — diagnostic output for growing the manifest,
//! never a conformance gate.
//!
//! Usage:
//!   cargo run -p quench-node-test --bin run-parallel
//!   cargo run -p quench-node-test --bin run-parallel -- --profile framework-core
//!   cargo run -p quench-node-test --bin run-parallel -- --triage [--filter NAME]

use std::path::PathBuf;
use std::process::ExitCode;

use quench_node_test::case_process::{
    CaseObservation, DEFAULT_CASE_TIMEOUT_SECS, cleanup_adopted_children, observe_parallel_case,
    worker_entry,
};
use quench_harness::verdict::Verdict;

#[path = "run-parallel/all.rs"]
mod all;
#[path = "run-parallel/checkpoint.rs"]
mod checkpoint;
#[path = "run-parallel/pending.rs"]
mod pending;

use all::run_all;

const PARALLEL_DIR: &str = "tests/node/test/parallel";

fn main() -> ExitCode {
    #[cfg(target_os = "linux")]
    if let Err(error) = quench::shared_run::initialize_cli_process_signals() {
        eprintln!("initialize CLI process signals: {error}");
        return std::process::ExitCode::FAILURE;
    }

    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(code) = worker_entry(&args) {
        return code;
    }
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        print_help();
        return ExitCode::SUCCESS;
    }
    if let Some(path) = value_of(&args, "--one") {
        return run_one(PathBuf::from(path));
    }
    if args.iter().any(|arg| arg == "--triage-one") {
        eprintln!("error: obsolete private worker invocation");
        return ExitCode::from(2);
    }
    if args.iter().any(|a| a == "--triage") {
        return triage(value_of(&args, "--filter"), timeout_arg(&args));
    }
    if args.iter().any(|a| a == "--all") {
        return run_all_from_args(&args);
    }
    run_manifest_from_args(&args)
}

/// Run the checked-in manifest, or the reviewed profile named by `--profile`.
fn run_manifest_from_args(args: &[String]) -> ExitCode {
    let profile = value_of(args, "--profile");
    if args.iter().any(|arg| arg == "--profile") && profile.is_none() {
        eprintln!("error: --profile requires a profile name");
        return ExitCode::from(2);
    }
    run_manifest(profile.map(String::as_str), timeout_arg(args))
}

/// The value that follows `flag`, when the flag appears with one.
fn value_of<'a>(args: &'a [String], flag: &str) -> Option<&'a String> {
    args.iter()
        .position(|arg| arg == flag)
        .and_then(|index| args.get(index + 1))
}

/// The `--timeout-secs` value, or the default case timeout when absent or unparsable.
fn timeout_arg(args: &[String]) -> u64 {
    value_of(args, "--timeout-secs")
        .and_then(|value| value.parse().ok())
        .unwrap_or(DEFAULT_CASE_TIMEOUT_SECS)
}

/// Parse the `--all` options and run the whole parallel directory.
fn run_all_from_args(args: &[String]) -> ExitCode {
    let filter = value_of(args, "--filter");
    let jobs = value_of(args, "--jobs")
        .and_then(|value| value.parse::<usize>().ok())
        .filter(|jobs| *jobs > 0)
        .unwrap_or_else(|| {
            std::thread::available_parallelism()
                .map(usize::from)
                .unwrap_or(1)
        });
    let root = match args.iter().position(|arg| arg == "--parallel-dir") {
        Some(index) => match args.get(index + 1) {
            Some(path) => PathBuf::from(path),
            None => {
                eprintln!("error: --parallel-dir requires a directory");
                return ExitCode::from(2);
            }
        },
        None => PathBuf::from(PARALLEL_DIR),
    };
    run_all(
        filter,
        timeout_arg(args),
        jobs,
        value_of(args, "--results"),
        value_of(args, "--checkpoint"),
        args.iter().any(|a| a == "--resume"),
        root,
    )
}

fn print_help() {
    println!("run-parallel: execute Node parallel fixtures through quench");
    println!();
    println!("usage:");
    println!("  run-parallel                         run the checked-in stage manifest");
    println!("  run-parallel --profile NAME          run a tagged manifest subset");
    println!("  run-parallel --one PATH               run one fixture");
    println!("  run-parallel --all [options]         run the recursive fixture inventory");
    println!("  run-parallel --triage [options]        print passing triage fixtures");
    println!("  --timeout-secs N                     isolate fixtures for N seconds (default 30)");
    println!();
    println!("options for --all:");
    println!("  --parallel-dir PATH use another unchanged Node parallel checkout");
    println!("  --filter NAME       restrict fixtures by filename");
    println!("  --timeout-secs N    isolate each fixture with an N-second timeout (default 30)");
    println!(
        "  --jobs N            run up to N isolated fixtures concurrently (default: available CPUs)"
    );
    println!("  --results PATH      write machine-readable results and inventory hash");
    println!("  --checkpoint PATH   persist each completed fixture as JSONL");
    println!("  --resume            continue completed fixtures from --checkpoint");
}

fn run_one(path: PathBuf) -> ExitCode {
    let executable = match std::env::current_exe() {
        Ok(executable) => executable,
        Err(error) => {
            eprintln!("worker executable: {error}");
            return ExitCode::from(2);
        }
    };
    match observe_parallel_case(
        &executable,
        &path,
        std::time::Duration::from_secs(DEFAULT_CASE_TIMEOUT_SECS),
    ) {
        Ok(observation) => {
            use std::io::Write;
            if std::io::stdout().write_all(&observation.stdout).is_err()
                || std::io::stderr().write_all(&observation.stderr).is_err()
            {
                return ExitCode::from(2);
            }
            let result = observation.outcome();
            println!("{} {}", result.label().to_uppercase(), path.display());
            if result == Verdict::Pass {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            }
        }
        Err(error) => {
            eprintln!("worker {}: {error}", path.display());
            ExitCode::from(2)
        }
    }
}

fn run_manifest(profile: Option<&str>, timeout_secs: u64) -> ExitCode {
    quench_node_test::parallel_profile::run(profile, None, timeout_secs)
}

fn triage(filter: Option<&String>, timeout_secs: u64) -> ExitCode {
    if !std::path::Path::new(PARALLEL_DIR).is_dir() {
        eprintln!(
            "error: upstream Node fixture directory is missing: {PARALLEL_DIR}\n\
             initialize the tests/node submodule before running triage"
        );
        return ExitCode::from(2);
    }
    let entries = match quench_node_test::stages::discover_fixtures(&PathBuf::from(PARALLEL_DIR)) {
        Ok(entries) => entries,
        Err(error) => {
            eprintln!("error: fixture discovery: {error}");
            return ExitCode::from(2);
        }
    };
    let mut entries: Vec<PathBuf> = entries
        .into_iter()
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| {
                    name.starts_with("test-")
                        && filter.as_ref().is_none_or(|f| name.contains(f.as_str()))
                })
        })
        .collect();
    entries.sort();
    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("run-parallel"));
    let mut passed = 0;
    for path in &entries {
        if matches!(triage_one(&exe, path, timeout_secs), Verdict::Pass) {
            println!("{}", path.file_name().unwrap().to_string_lossy());
            passed += 1;
        }
    }
    eprintln!("triage: {passed} passed of {}", entries.len());
    ExitCode::SUCCESS
}

fn triage_one(exe: &std::path::Path, path: &std::path::Path, timeout_secs: u64) -> Verdict {
    match observe_parallel_case(exe, path, std::time::Duration::from_secs(timeout_secs)) {
        Ok(observation) => observation.outcome(),
        Err(error) => {
            eprintln!("worker {}: {error}", path.display());
            Verdict::Unclassified
        }
    }
}

fn outcome_of(observation: &Result<CaseObservation, String>) -> Verdict {
    observation
        .as_ref()
        .map(|record| record.outcome())
        .unwrap_or(Verdict::Unclassified)
}
