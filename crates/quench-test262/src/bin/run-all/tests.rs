//! Unit tests for run-all's grading, failure families, case processes and ratchet.

use std::{
    collections::HashSet,
    env, fs,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use quench_runtime::ExecutionMode;
use quench_test262::reporting::{classify_outcome, normalize_failure};
use quench_test262::waivers::Waivers;

use super::cases::run_case_process;
use super::ratchet::update_ratchet_at;
use super::report::{collect_report, metadata_test_basename};
use super::{RatchetResult, RatchetVerdict};

/// A per-case timeout no fixture in these tests comes near.
const TEST_TIMEOUT: Duration = Duration::from_millis(900_000);

/// A fresh scratch directory whose name is unique to this run.
fn scratch_directory(label: &str) -> PathBuf {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    env::temp_dir().join(format!("quench-test262-{label}-{unique}"))
}

/// The fixture paths `names` under a suite root's `test/` tree.
fn suite_files(root: &Path, names: &[&str]) -> Vec<PathBuf> {
    names
        .iter()
        .map(|name| root.join("test").join(name))
        .collect()
}

/// The waivers Node records for `waived.js`, failing as `FAIL: as Node`.
fn node_waivers() -> Waivers {
    Waivers::from_json(&serde_json::json!({
        "schema":1,"engine":"quench","groups":[{"id":"node","reason":"Node agrees",
        "cases":[{"path":"waived.js","failure":"FAIL: as Node"}]}]
    }))
    .unwrap()
}

#[test]
fn failure_families_normalize_values_and_numbers() {
    assert_eq!(
        normalize_failure("Expected SameValue(«17», «false») at 'fixture-42.js'"),
        "Expected SameValue(«…», «…») at '…'"
    );
}

#[test]
fn metadata_failures_cluster_by_their_specified_basename() {
    assert_eq!(
        metadata_test_basename(Path::new("test/built-ins/Array/prototype/name.js")),
        Some("name.js".into())
    );
    assert_eq!(
        metadata_test_basename(Path::new("test/built-ins/TypedArray/prototype/length.js")),
        Some("length.js".into())
    );
    assert_eq!(
        metadata_test_basename(Path::new("test/built-ins/Array/prop-desc.js")),
        Some("prop-desc.js".into())
    );
    assert_eq!(
        metadata_test_basename(Path::new("test/built-ins/Array/prototype/set.js")),
        None
    );
    assert_eq!(
        metadata_test_basename(Path::new("test/built-ins/Array/not-a-constructor.js")),
        Some("not-a-constructor.js".into())
    );
}

#[test]
fn case_failures_keep_timeout_and_crash_categories() {
    assert_eq!(classify_outcome("timed_out after 15ms").label(), "timeout");
    assert_eq!(
        classify_outcome("case process exited with signal: 11").label(),
        "crash"
    );
    assert_eq!(classify_outcome("quench runtime: TypeError").label(), "fail");
}

#[cfg(unix)]
#[test]
fn case_process_drains_large_stderr_before_deadline() {
    use std::os::unix::fs::PermissionsExt;

    let directory = scratch_directory("stderr");
    fs::create_dir_all(&directory).unwrap();
    let executable = directory.join("case-worker");
    fs::write(
        &executable,
        "#!/bin/sh\nhead -c 131072 /dev/zero >&2\nexit 1\n",
    )
    .unwrap();
    fs::set_permissions(&executable, fs::Permissions::from_mode(0o755)).unwrap();
    let fixture = directory.join("fixture.js");

    let failure = run_case_process(
        &executable,
        &directory,
        &fixture,
        Duration::from_secs(5),
        ExecutionMode::Interpreted,
        false,
    )
    .unwrap_err();

    assert_eq!(failure.len(), 131072);
    assert!(!failure.starts_with("timed_out"));
    fs::remove_dir_all(directory).unwrap();
}

/// One ratchet update of `baseline` for a run of `files` with `outcomes`, as the runner performs it.
fn observe_run(
    baseline: &Path,
    root: &Path,
    files: &[PathBuf],
    outcomes: &[Result<(), String>],
    accepted: bool,
) -> RatchetResult {
    update_ratchet_at(
        baseline,
        root,
        files,
        outcomes,
        accepted,
        &HashSet::new(),
        TEST_TIMEOUT,
        true,
    )
    .unwrap()
}

#[test]
fn ratchet_keeps_the_baseline_through_incomplete_runs() {
    let directory = scratch_directory("ratchet");
    let baseline = directory.join("ratchet.json");
    let root = directory.join("suite");
    let files = suite_files(&root, &["a.js", "b.js"]);

    let first = observe_run(&baseline, &root, &files, &[Ok(()), Ok(())], true);
    assert_eq!(first.verdict, RatchetVerdict::BaselineCreated);
    assert!(first.regressions.is_empty());
    let mut saved: serde_json::Value =
        serde_json::from_slice(&fs::read(&baseline).unwrap()).unwrap();
    saved["test_marker"] = serde_json::json!("keep on incomplete run");
    fs::write(&baseline, format!("{saved}\n")).unwrap();

    let truncated = observe_run(&baseline, &root, &files, &[Ok(())], true);
    assert_eq!(truncated.verdict, RatchetVerdict::Incomplete);
    assert!(truncated.regressions.is_empty());

    let added = [files[0].clone(), files[1].clone(), root.join("test/c.js")];
    let incomplete = observe_run(
        &baseline,
        &root,
        &added,
        &[Ok(()), Ok(()), Err("new test failed".into())],
        false,
    );
    assert_eq!(incomplete.verdict, RatchetVerdict::Incomplete);
    assert!(incomplete.regressions.is_empty());
    let saved: serde_json::Value = serde_json::from_slice(&fs::read(&baseline).unwrap()).unwrap();
    assert_eq!(saved["test_marker"], "keep on incomplete run");
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn ratchet_names_lost_passes_as_regressions() {
    let directory = scratch_directory("ratchet-regress");
    let baseline = directory.join("ratchet.json");
    let root = directory.join("suite");
    let files = suite_files(&root, &["a.js", "b.js"]);
    observe_run(&baseline, &root, &files, &[Ok(()), Ok(())], true);

    let second = observe_run(
        &baseline,
        &root,
        &files,
        &[Ok(()), Err("expected failure".into())],
        false,
    );
    assert_eq!(second.verdict, RatchetVerdict::Regressed);
    assert_eq!(second.regressions, ["b.js"]);
    let saved: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&baseline).unwrap()).unwrap();
    assert_eq!(saved["passes"], serde_json::json!(["a.js", "b.js"]));
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn accepted_waived_failures_freeze_only_observed_passes() {
    let directory = scratch_directory("waived");
    let baseline = directory.join("ratchet.json");
    let root = directory.join("suite");
    let files = suite_files(&root, &["a.js", "waived.js"]);
    let outcomes = [Ok(()), Err("FAIL: as Node".to_owned())];
    let report = collect_report(&files, &outcomes, &node_waivers(), &root.join("test"));
    assert_eq!(
        (report.passed, report.failed, report.waived.len()),
        (1, 1, 1)
    );
    assert!(report.failures.is_empty());

    let created = update_ratchet_at(
        &baseline,
        &root,
        &files,
        &outcomes,
        report.failures.is_empty(),
        &HashSet::new(),
        TEST_TIMEOUT,
        true,
    )
    .unwrap();
    assert_eq!(created.verdict, RatchetVerdict::BaselineCreated);
    let saved: serde_json::Value = serde_json::from_slice(&fs::read(&baseline).unwrap()).unwrap();
    assert_eq!(saved["passes"], serde_json::json!(["a.js"]));
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn waived_cases_that_stop_passing_are_settled_not_lost() {
    let directory = scratch_directory("waived-settle");
    let baseline = directory.join("ratchet.json");
    let root = directory.join("suite");
    let files = suite_files(&root, &["a.js", "waived.js"]);
    let outcomes = [Ok(()), Err("FAIL: as Node".to_owned())];
    observe_run(&baseline, &root, &files, &[Ok(()), Ok(())], true);

    // A case that passed when frozen and is now waived is settled, not lost.
    let lost = observe_run(&baseline, &root, &files, &outcomes, true);
    assert_eq!(lost.regressions, ["waived.js"]);
    let waived = HashSet::from(["waived.js".to_owned()]);
    let settled = update_ratchet_at(
        &baseline,
        &root,
        &files,
        &outcomes,
        true,
        &waived,
        TEST_TIMEOUT,
        true,
    )
    .unwrap();
    assert!(settled.regressions.is_empty());
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn waived_cases_that_drift_or_start_passing_are_rejected() {
    let root = scratch_directory("waived-drift").join("suite");
    let files = suite_files(&root, &["a.js", "waived.js"]);
    let waivers = node_waivers();
    let test_root = root.join("test");

    let drifted = [Ok(()), Err("FAIL: different".to_owned())];
    let report = collect_report(&files, &drifted, &waivers, &test_root);
    assert_eq!(report.failures.len(), 1);

    let stale = [Ok(()), Ok(())];
    let report = collect_report(&files, &stale, &waivers, &test_root);
    assert!(report.failures[0].1.contains("now passes"));
}
