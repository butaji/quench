use super::checkpoint::load_checkpoint;
use super::pending::observe_pending_fixtures;
use super::*;
use std::io::BufWriter;

pub(super) fn run_all(
    filter: Option<&String>,
    timeout_secs: u64,
    jobs: usize,
    results_path: Option<&String>,
    checkpoint_path: Option<&String>,
    resume: bool,
    root: PathBuf,
) -> ExitCode {
    let (runtime_commit, tests_node_commit) = commit_identities(&root);
    let entries = match select_entries(&root, filter) {
        Ok(entries) => entries,
        Err(code) => return code,
    };
    let inventory_hash = inventory_hash(&entries);
    let observations = match gather_observations(
        &entries,
        inventory_hash,
        (jobs, timeout_secs, resume, checkpoint_path),
    ) {
        Ok(observations) => observations,
        Err(code) => return code,
    };
    let (results, counts) = pair_and_count(&entries, observations);
    print_totals(counts, entries.len(), inventory_hash);
    if let Some(path) = results_path {
        if let Err(code) = save_results(
            path,
            &results,
            inventory_hash,
            timeout_secs,
            jobs,
            &runtime_commit,
            &tests_node_commit,
        ) {
            return code;
        }
    }
    gate_exit(counts[0] + counts[1], entries.len())
}

/// Print the one-line verdict counts for the whole run.
fn print_totals(counts: [usize; RunResult::COUNT], total: usize, inventory_hash: u64) {
    let [passed, skipped, failed, timeout, crash, unclassified] = counts;
    println!(
        "all: pass={passed} skip={skipped} fail={failed} timeout={timeout} crash={crash} unclassified={unclassified} total={total} inventory_hash={inventory_hash:016x}"
    );
}

/// Discover the manifest entries under `root` whose file names begin with `test-`
/// and contain the optional filter.
fn select_entries(
    root: &std::path::Path,
    filter: Option<&String>,
) -> Result<Vec<PathBuf>, ExitCode> {
    let mut entries = match quench_node_test::stages::discover_fixtures(root) {
        Ok(entries) => entries,
        Err(error) => {
            eprintln!("error: fixture discovery: {error}");
            return Err(ExitCode::from(2));
        }
    };
    entries.retain(|path| {
        path.file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with("test-"))
            && filter.is_none_or(|needle| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.contains(needle))
            })
    });
    Ok(entries)
}

/// Load the observations restored from a checkpoint when resuming; `None` marks a pending fixture.
fn resume_observations(
    entries: &[PathBuf],
    inventory_hash: u64,
    resume: bool,
    checkpoint_path: Option<&String>,
) -> Result<Vec<Option<Result<CaseObservation, String>>>, ExitCode> {
    if resume && checkpoint_path.is_none() {
        eprintln!("error: --resume requires --checkpoint PATH");
        return Err(ExitCode::from(2));
    }
    let mut observations = (0..entries.len()).map(|_| None).collect::<Vec<_>>();
    if resume {
        let path = checkpoint_path.expect("resume requires checkpoint path");
        match load_checkpoint(path, inventory_hash, entries) {
            Ok(restored) => {
                for (index, observation) in restored {
                    observations[index] = Some(observation);
                }
            }
            Err(error) => {
                eprintln!("error: cannot resume {path}: {error}");
                return Err(ExitCode::from(2));
            }
        }
    }
    Ok(observations)
}

/// Restore checkpointed results, then observe the rest and append them to the checkpoint.
fn gather_observations(
    entries: &[PathBuf],
    inventory_hash: u64,
    (jobs, timeout_secs, resume, checkpoint_path): (usize, u64, bool, Option<&String>),
) -> Result<Vec<Option<Result<CaseObservation, String>>>, ExitCode> {
    let mut observations = resume_observations(entries, inventory_hash, resume, checkpoint_path)?;
    observe_remaining(
        entries,
        &mut observations,
        jobs,
        timeout_secs,
        inventory_hash,
        checkpoint_path,
    )?;
    Ok(observations)
}

/// Observe every fixture without a restored result, appending each one to the checkpoint.
fn observe_remaining(
    entries: &[PathBuf],
    observations: &mut [Option<Result<CaseObservation, String>>],
    jobs: usize,
    timeout_secs: u64,
    inventory_hash: u64,
    checkpoint_path: Option<&String>,
) -> Result<(), ExitCode> {
    let pending_indices = observations
        .iter()
        .enumerate()
        .filter_map(|(index, observation)| observation.is_none().then_some(index))
        .collect::<Vec<_>>();
    let mut checkpoint_writer = open_checkpoint_writer(checkpoint_path)?;
    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("run-parallel"));
    let checkpoint_error = observe_pending_fixtures(
        entries,
        &pending_indices,
        jobs,
        timeout_secs,
        &exe,
        observations,
        &mut checkpoint_writer,
        inventory_hash,
    );
    cleanup_adopted_children();
    match checkpoint_error {
        Some(error) => {
            eprintln!("error: cannot write checkpoint: {error}");
            Err(ExitCode::from(2))
        }
        None => Ok(()),
    }
}

/// Pair each fixture with its observation, using a generic failure when none was returned.
fn pair_results(
    entries: &[PathBuf],
    observations: Vec<Option<Result<CaseObservation, String>>>,
) -> Vec<(&PathBuf, Result<CaseObservation, String>)> {
    entries
        .iter()
        .zip(observations)
        .map(|(path, observation)| {
            let observation =
                observation.unwrap_or_else(|| Err("fixture worker did not return a result".into()));
            (path, observation)
        })
        .collect()
}

/// Pair the observations with their fixtures and count the outcomes.
fn pair_and_count(
    entries: &[PathBuf],
    observations: Vec<Option<Result<CaseObservation, String>>>,
) -> (
    Vec<(&PathBuf, Result<CaseObservation, String>)>,
    [usize; RunResult::COUNT],
) {
    let results = pair_results(entries, observations);
    let counts = outcome_counts(&results);
    (results, counts)
}

/// Count the outcome of every paired fixture, in `RunResult` order.
fn outcome_counts(
    results: &[(&PathBuf, Result<CaseObservation, String>)],
) -> [usize; RunResult::COUNT] {
    let mut counts = [0usize; RunResult::COUNT];
    for (_, observation) in results {
        counts[outcome_of(observation) as usize] += 1;
    }
    counts
}

fn open_checkpoint_writer(
    path: Option<&String>,
) -> Result<Option<BufWriter<std::fs::File>>, ExitCode> {
    let Some(path) = path else {
        return Ok(None);
    };
    match std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        Ok(file) => Ok(Some(BufWriter::new(file))),
        Err(error) => {
            eprintln!("error: cannot open checkpoint {path}: {error}");
            Err(ExitCode::from(2))
        }
    }
}

fn gate_exit(passed: usize, total: usize) -> ExitCode {
    if total != 0 && passed == total {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

fn write_results(
    path: &str,
    results: &[(&PathBuf, Result<CaseObservation, String>)],
    inventory_hash: u64,
    timeout_secs: u64,
    jobs: usize,
    runtime_commit: &str,
    tests_node_commit: &str,
) -> std::io::Result<()> {
    let records: Vec<_> = results
        .iter()
        .map(|(fixture, observation)| {
            let result = outcome_of(observation);
            serde_json::json!({"fixture":fixture,"status":result.label(),"observation":observation})
        })
        .collect();
    let report = serde_json::json!({
        "schema_version":2,"inventory_hash":format!("{inventory_hash:016x}"),"timeout_secs":timeout_secs,"jobs":jobs,
        "node_version":node_version_output(),
        "runtime_commit":runtime_commit,
        "tests_node_commit":tests_node_commit,
        "platform":format!("{}-{}",std::env::consts::OS,std::env::consts::ARCH),
        "results":records,
    });
    let bytes = serde_json::to_vec_pretty(&report).map_err(std::io::Error::other)?;
    std::fs::write(path, bytes)
}

fn inventory_hash(entries: &[PathBuf]) -> u64 {
    entries.iter().fold(0xcbf29ce484222325u64, |hash, path| {
        let hash = path.to_string_lossy().bytes().fold(hash, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
        });
        std::fs::read(path)
            .unwrap_or_default()
            .into_iter()
            .fold(hash, |hash, byte| {
                (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
            })
    })
}

fn command_output(program: &str, args: &[&str]) -> String {
    std::process::Command::new(program)
        .args(args)
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string())
        .filter(|output| !output.is_empty())
        .unwrap_or_else(|| "unknown".to_string())
}

fn node_version_output() -> String {
    if let Some(executable) = std::env::var_os("QUENCH_NODE_TEST_EXECUTABLE") {
        return std::process::Command::new(executable)
            .arg("--version")
            .output()
            .ok()
            .filter(|output| output.status.success())
            .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string())
            .filter(|output| !output.is_empty())
            .unwrap_or_else(|| "unknown".to_string());
    }
    command_output("node", &["--version"])
}

/// The runtime and `tests/node` checkout identities recorded with the results.
fn commit_identities(root: &std::path::Path) -> (String, String) {
    let runtime_commit = command_output("git", &["rev-parse", "HEAD"]);
    let tests_node_commit =
        command_output("git", &["-C", &root.to_string_lossy(), "rev-parse", "HEAD"]);
    (runtime_commit, tests_node_commit)
}

/// Write the results file, reporting a failure as the runner's exit code.
fn save_results(
    path: &str,
    results: &[(&PathBuf, Result<CaseObservation, String>)],
    inventory_hash: u64,
    timeout_secs: u64,
    jobs: usize,
    runtime_commit: &str,
    tests_node_commit: &str,
) -> Result<(), ExitCode> {
    write_results(
        path,
        results,
        inventory_hash,
        timeout_secs,
        jobs,
        runtime_commit,
        tests_node_commit,
    )
    .map_err(|error| {
        eprintln!("error: cannot write {path}: {error}");
        ExitCode::from(2)
    })
}
