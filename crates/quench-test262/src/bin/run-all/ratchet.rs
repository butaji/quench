//! The expected pass set: frozen explicitly, or advanced from clean observed outcomes.

use std::{
    collections::HashSet,
    env,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

use quench_test262::ratchet::{
    DEFAULT_RATCHET, PassSet, RATCHET_ENGINE, RATCHET_SCHEMA_VERSION,
    relative_test_path as report_path,
};
use quench_test262::{StageReport, worker_jobs};

use super::RatchetResult;
use super::report::{source_provenance, write_json};

// Explicit planning assumption: no case processes or observed outcomes are created.
pub(super) fn freeze_expected_pass_set(root: &Path, files: &[PathBuf]) -> Result<(), String> {
    let path = env::var_os("TEST262_RATCHET")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(DEFAULT_RATCHET));
    if path.exists() || files.is_empty() {
        return Err(
            "expected pass set requires a nonempty inventory and a new ratchet path".into(),
        );
    }
    let (revision, source_dirty) = source_provenance();
    let suite_revision = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["rev-parse", "HEAD"])
        .output()
        .map_err(|error| format!("suite revision: {error}"))?;
    if !suite_revision.status.success() {
        return Err("cannot identify the expected inventory's suite revision".into());
    }
    let baseline = serde_json::json!({
        "schema":RATCHET_SCHEMA_VERSION, "engine":RATCHET_ENGINE, "basis":"user_assumption",
        "provenance":{
            "source_revision":revision, "source_dirty":source_dirty,
            "suite_revision":String::from_utf8_lossy(&suite_revision.stdout).trim(),
        },
        "discovered":files.len(),
        "passes":files.iter().map(|path| report_path(path, &root.join("test"))).collect::<Vec<_>>(),
    });
    write_json(path.clone(), &baseline)?;
    println!(
        "next expected pass set={} basis=user_assumption path={}",
        files.len(),
        path.display()
    );
    Ok(())
}

pub(super) fn update_ratchet(
    root: &Path,
    files: &[PathBuf],
    outcomes: &[Result<(), String>],
    report: &StageReport,
    timeout: Duration,
    full_inventory: bool,
) -> Result<RatchetResult, String> {
    let path = env::var_os("TEST262_RATCHET")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(DEFAULT_RATCHET));
    let accepted = report.failures.is_empty();
    let test_root = root.join("test");
    let waived = report
        .waived
        .iter()
        .map(|path| report_path(path, &test_root))
        .collect::<HashSet<_>>();
    update_ratchet_at(
        &path,
        root,
        files,
        outcomes,
        accepted,
        &waived,
        timeout,
        full_inventory,
    )
}

/// `accepted` says every outcome passed or failed exactly as its Node waiver
/// records; a clean run freezes only the observed passes. A formerly passing
/// case that now fails as its waiver records (`waived`) is no regression: the
/// manifest records that Node arbitrated it.
#[allow(clippy::too_many_arguments)]
pub(super) fn update_ratchet_at(
    path: &Path,
    root: &Path,
    files: &[PathBuf],
    outcomes: &[Result<(), String>],
    accepted: bool,
    waived: &HashSet<String>,
    timeout: Duration,
    full_inventory: bool,
) -> Result<RatchetResult, String> {
    if !full_inventory {
        return Ok(RatchetResult {
            verdict: "skipped_partial",
            regressions: Vec::new(),
        });
    }
    let had_baseline = path.exists();
    let current_passes = observed_passes(files, outcomes, &root.join("test"));
    let regressions = lost_passes(path, files, outcomes, &current_passes, waived)?;
    let clean = outcomes.len() == files.len() && accepted && !files.is_empty();
    if regressions.is_empty() && clean {
        write_observed_baseline(path, files, current_passes, timeout)?;
    }
    Ok(RatchetResult {
        verdict: ratchet_verdict(!regressions.is_empty(), clean, had_baseline),
        regressions,
    })
}

fn observed_passes(
    files: &[PathBuf],
    outcomes: &[Result<(), String>],
    test_root: &Path,
) -> HashSet<String> {
    files
        .iter()
        .zip(outcomes)
        .filter(|&(_path, outcome)| outcome.is_ok())
        .map(|(path, _outcome)| report_path(path, test_root))
        .collect()
}

/// The frozen passes that this run loses without a waiver settling them.
fn lost_passes(
    path: &Path,
    files: &[PathBuf],
    outcomes: &[Result<(), String>],
    current_passes: &HashSet<String>,
    waived: &HashSet<String>,
) -> Result<Vec<String>, String> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    let baseline = PassSet::read(path)?;
    if outcomes.len() != files.len() || files.is_empty() {
        return Ok(Vec::new());
    }
    let settled = current_passes.union(waived).cloned().collect();
    Ok(baseline.regressions(&settled, |_| true))
}

/// Freeze the observed passes as the baseline, sorted so that the file diffs cleanly.
fn write_observed_baseline(
    path: &Path,
    files: &[PathBuf],
    current_passes: HashSet<String>,
    timeout: Duration,
) -> Result<(), String> {
    let mut passes = current_passes.into_iter().collect::<Vec<_>>();
    passes.sort();
    let (revision, source_dirty) = source_provenance();
    let binary =
        env::current_exe().map_err(|error| format!("runner executable lookup failed: {error}"))?;
    let baseline = serde_json::json!({
        "schema": RATCHET_SCHEMA_VERSION,
        "engine": RATCHET_ENGINE,
        "basis": "observed",
        "provenance": {
            "source_revision": revision,
            "source_dirty": source_dirty,
            "binary": binary,
            "host": format!("{}-{}", env::consts::OS, env::consts::ARCH),
            "timeout_ms": timeout.as_millis(),
            "jobs": worker_jobs(),
        },
        "discovered": files.len(),
        "passes": passes,
    });
    write_json(path.to_path_buf(), &baseline)
}

fn ratchet_verdict(regressed: bool, clean: bool, had_baseline: bool) -> &'static str {
    if regressed {
        "regressed"
    } else if clean && had_baseline {
        "clean"
    } else if clean {
        "baseline_created"
    } else if had_baseline {
        "incomplete"
    } else {
        "awaiting_baseline"
    }
}
