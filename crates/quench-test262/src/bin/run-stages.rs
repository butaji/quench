use std::{
    env,
    io::{self, Read},
    path::{Path, PathBuf},
    process::{ChildStderr, Command, ExitCode, Stdio},
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::Duration,
};

use quench_test262::ratchet::{DEFAULT_RATCHET, PassSet};
use quench_test262::waivers::Waivers;
use quench_test262::{
    HarnessCache, Test262Runner, Test262RuntimeHost, TestOutcome, required_timeout_ms,
    resolve_stages, worker_jobs,
};
use wait_timeout::ChildExt;

const MAX_CASES_PER_BATCH: usize = 100;
const DEFAULT_MAX_FAILURES: usize = 12;

#[path = "run-stages/batch.rs"]
mod batch;
use batch::run_batch;
#[path = "run-stages/stage.rs"]
mod stage;
use stage::{Grading, StageTally, ratchet_regressed, run_stage_batches, stage_files};

#[derive(Debug)]
struct Args {
    from: u32,
    to: Option<u32>,
    filter: Option<String>,
    continue_on_failure: bool,
    max_failures: usize,
    list: bool,
    help: bool,
    root: PathBuf,
}

#[derive(Default)]
struct FailureFamily {
    count: usize,
    examples: Vec<String>,
}

fn main() -> ExitCode {
    if env::args().nth(1).as_deref() == Some("--test-worker") {
        if let Err(error) = required_timeout_ms() {
            eprintln!("FAIL: {error}");
            return ExitCode::from(2);
        }
        return match thread::Builder::new()
            .name("test262-case".into())
            .stack_size(quench_runtime::WORKER_STACK_SIZE)
            .spawn(run_test_worker)
        {
            Ok(worker) => worker.join().unwrap_or_else(|_| ExitCode::from(1)),
            Err(error) => {
                eprintln!("FAIL: test worker thread: {error}");
                ExitCode::from(1)
            }
        };
    }
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("FAIL: {error}");
            ExitCode::from(1)
        }
    }
}

fn run() -> Result<(), String> {
    let args = parse_args()?;
    if args.help {
        println!(
            "usage: run-stages [--from N] [--to N] [--continue] [--max-failures N] [--list] [--root DIR] [--filter TEXT] [to | from to [path-filter]]"
        );
        return Ok(());
    }
    let stages = resolve_stages(&args.root)?;
    if args.list {
        for stage in &stages {
            println!("{:>3}: {}", stage.id, stage.path);
        }
        return Ok(());
    }
    let selected_stages = select_stages(&stages, &args)?;
    let timeout = Duration::from_millis(required_timeout_ms()?);
    let executable =
        env::current_exe().map_err(|error| format!("stage executable lookup failed: {error}"))?;
    let baseline = ratchet_baseline()?;
    let waivers = Waivers::pinned()?;
    let provenance = run_provenance(&executable, timeout)?;
    let mut totals = Totals::default();
    let mut report_outcomes = Vec::new();
    for stage in &selected_stages {
        let files = stage_files(stage, &stages, &args)?;
        totals.selected += files.len();
        let grading = Grading {
            stage,
            test_root: args.root.join("test"),
            waivers: &waivers,
            max_failures: args.max_failures,
        };
        let tally = run_stage_batches(
            &grading,
            &files,
            &executable,
            &args,
            timeout,
            &mut report_outcomes,
        )?;
        totals.add(&tally);
        write_outcome_report(&report_outcomes, &provenance)?;
        let stage_regressed =
            ratchet_regressed(baseline.as_ref(), stage, &stages, &args, &tally.settled);
        let stage_failed = stage_regressed || tally.failed != 0;
        if tally.failed != 0 {
            print_failure_families(&tally.failures, tally.failed);
        }
        if stage_failed {
            totals.has_failure = true;
            if !args.continue_on_failure {
                let reason = if stage_regressed {
                    "regressed"
                } else {
                    "failed"
                };
                return Err(format!("stage {} {reason}", stage.id));
            }
        }
    }
    if totals.selected == 0 {
        return Err("stage selection discovered no tests".into());
    }
    println!(
        "stages={} passed={} waived={} failed={} total={}",
        selected_stages.len(),
        totals.passed,
        totals.waived,
        totals.failed,
        totals.passed + totals.waived + totals.failed
    );
    if totals.has_failure {
        Err("one or more selected stages failed".into())
    } else {
        Ok(())
    }
}

/// The counts across every selected stage of one run.
#[derive(Default)]
struct Totals {
    selected: usize,
    passed: usize,
    waived: usize,
    failed: usize,
    has_failure: bool,
}

impl Totals {
    fn add(&mut self, tally: &StageTally) {
        self.passed += tally.passed;
        self.waived += tally.waived;
        self.failed += tally.failed;
    }
}

/// The baseline pass set: required when `TEST262_RATCHET` names one, else optional.
fn ratchet_baseline() -> Result<Option<PassSet>, String> {
    let ratchet_path = env::var_os("TEST262_RATCHET")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(DEFAULT_RATCHET));
    // An explicitly selected baseline must exist; the historical default is optional.
    if ratchet_path.exists() || env::var_os("TEST262_RATCHET").is_some() {
        Ok(Some(PassSet::read(&ratchet_path)?))
    } else {
        Ok(None)
    }
}

fn print_failure_families(
    failures: &std::collections::HashMap<String, FailureFamily>,
    failure_count: usize,
) {
    let mut families = failures.iter().collect::<Vec<_>>();
    families.sort_by(|(left_family, left), (right_family, right)| {
        right
            .count
            .cmp(&left.count)
            .then_with(|| left_family.cmp(right_family))
    });
    eprintln!(
        "  failure families={} cases={}",
        families.len(),
        failure_count
    );
    let mut printed = 0;
    for (family, summary) in &families {
        eprintln!("  family count={}: {family}", summary.count);
        for path in &summary.examples {
            eprintln!("    {path}");
            printed += 1;
        }
    }
    if failure_count > printed {
        eprintln!(
            "  ... plus {} more failure examples",
            failure_count - printed
        );
    }
}

fn parse_args() -> Result<Args, String> {
    let mut args = env::args().skip(1);
    let mut from = 0;
    let mut to = None;
    let mut filter = None;
    let mut continue_on_failure = false;
    let mut max_failures = DEFAULT_MAX_FAILURES;
    let mut list = false;
    let mut help = false;
    let mut range_option_seen = false;
    let mut root = env::var_os("TEST262_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("tests/test262"));
    let mut positionals = Vec::new();

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--from" => {
                range_option_seen = true;
                from = parse_stage_arg(&mut args, "--from")?;
            }
            "--to" => {
                range_option_seen = true;
                to = Some(parse_stage_arg(&mut args, "--to")?);
            }
            "--continue" => continue_on_failure = true,
            "--max-failures" => {
                max_failures = args
                    .next()
                    .ok_or_else(|| "--max-failures requires an argument".to_string())?
                    .parse::<usize>()
                    .map_err(|_| "invalid --max-failures value".to_string())?;
            }
            "--list" => list = true,
            "--root" => {
                root = PathBuf::from(
                    args.next()
                        .ok_or_else(|| "--root requires an argument".to_string())?,
                );
            }
            "--filter" => {
                filter = Some(
                    args.next()
                        .ok_or_else(|| "--filter requires an argument".to_string())?,
                );
            }
            "--help" | "-h" => {
                help = true;
            }
            value if value.starts_with('-') => return Err(format!("unknown option: {value}")),
            value => positionals.push(value.to_string()),
        }
    }

    if !positionals.is_empty() && range_option_seen {
        return Err("positional stage range cannot be combined with --from or --to".into());
    }
    match positionals.as_slice() {
        [] => {}
        [end] => to = Some(parse_stage(end)?),
        [start, end] => {
            from = parse_stage(start)?;
            to = Some(parse_stage(end)?);
        }
        [start, end, path_filter] => {
            from = parse_stage(start)?;
            to = Some(parse_stage(end)?);
            if filter.replace(path_filter.clone()).is_some() {
                return Err("path filter was specified more than once".into());
            }
        }
        _ => {
            return Err(
                "usage: run-stages [--from N] [--to N] [--continue] [--max-failures N] [--list] [--root DIR] [--filter TEXT] [to | from to [path-filter]]".into(),
            )
        }
    }

    Ok(Args {
        from,
        to,
        filter,
        continue_on_failure,
        max_failures,
        list,
        help,
        root,
    })
}

fn parse_stage_arg(args: &mut impl Iterator<Item = String>, option: &str) -> Result<u32, String> {
    let value = args
        .next()
        .ok_or_else(|| format!("{option} requires an argument"))?;
    parse_stage(&value)
}

fn parse_stage(value: &str) -> Result<u32, String> {
    value
        .parse::<u32>()
        .map_err(|_| format!("invalid stage index: {value}"))
}

fn select_stages<'a>(
    stages: &'a [quench_test262::ResolvedStage],
    args: &Args,
) -> Result<Vec<&'a quench_test262::ResolvedStage>, String> {
    let end_id = args
        .to
        .or_else(|| stages.last().map(|stage| stage.id))
        .unwrap_or(args.from);
    if args.from > end_id {
        return Err(format!(
            "invalid stage range {}..={} (from greater than to)",
            args.from, end_id
        ));
    }
    let selected = stages
        .iter()
        .filter(|stage| stage.id >= args.from && stage.id <= end_id)
        .collect::<Vec<_>>();
    if selected.is_empty() {
        return Err(format!("no stages in range {}..={}", args.from, end_id));
    }
    Ok(selected)
}

fn run_provenance(binary: &Path, timeout: Duration) -> Result<serde_json::Value, String> {
    let revision = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .output()
        .map_err(|error| error.to_string())?;
    let dirty = Command::new("git")
        .args(["status", "--porcelain"])
        .output()
        .map_err(|error| error.to_string())?;
    if !revision.status.success() || !dirty.status.success() {
        return Err("cannot record source provenance".into());
    }
    Ok(serde_json::json!({
        "source_revision":String::from_utf8_lossy(&revision.stdout).trim(),
        "source_dirty":!dirty.stdout.is_empty(),"binary":binary,
        "host":format!("{}-{}",env::consts::OS,env::consts::ARCH),
        "timeout_ms":timeout.as_millis(),"jobs":worker_jobs(),
    }))
}

fn write_outcome_report(
    outcomes: &[serde_json::Value],
    provenance: &serde_json::Value,
) -> Result<(), String> {
    let report = quench_test262::reporting::outcome_report(outcomes, provenance.clone());
    let path = env::var_os("TEST262_REPORT")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("target/iteration/test262-stages-report.json"));
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    std::fs::write(
        path,
        serde_json::to_vec_pretty(&report).map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())
}

fn run_test_worker() -> ExitCode {
    let Some(path) = env::args_os().nth(2).map(PathBuf::from) else {
        eprintln!("FAIL: --test-worker requires a test path");
        return ExitCode::from(2);
    };
    let root = env::var_os("TEST262_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("tests/test262"));
    let mut runner = Test262Runner::new(Test262RuntimeHost::default());
    let mut harness = HarnessCache::new(root.join("harness"));
    match runner.run_file_with_cache(path, &mut harness) {
        Ok(TestOutcome::Pass) => ExitCode::SUCCESS,
        Ok(TestOutcome::Fail { reason }) => {
            eprintln!("{reason}");
            ExitCode::from(1)
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::from(1)
        }
    }
}
