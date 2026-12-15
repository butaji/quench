//! Immutable pass expectations shared by full and focused runner checks, and the run-all ratchet
//! that freezes them or advances them from clean observed outcomes.
use std::{
    collections::{BTreeSet, HashSet},
    env, fs,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

use crate::reporting::{source_provenance, write_json};
use crate::{StageReport, worker_jobs};

pub const RATCHET_SCHEMA_VERSION: u64 = 1;
pub const RATCHET_ENGINE: &str = "quench";

pub const DEFAULT_RATCHET: &str = "target/test262-quench-ratchet.json";
pub const RATCHET_VARIABLE: &str = "TEST262_RATCHET";

/// The expected pass set file: `TEST262_RATCHET`, else the default path.
pub fn ratchet_path() -> PathBuf {
    env::var_os(RATCHET_VARIABLE)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(DEFAULT_RATCHET))
}

/// Stable test identity used by reports and both ratchet scopes.
pub fn relative_test_path(path: &Path, test_root: &Path) -> String {
    path.strip_prefix(test_root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

/// The frozen pass set is an expectation, not a report of the current run.
pub struct PassSet {
    passes: BTreeSet<String>,
}

impl PassSet {
    pub fn read(path: &Path) -> Result<Self, String> {
        let contents = fs::read_to_string(path)
            .map_err(|error| format!("read Test262 ratchet {}: {error}", path.display()))?;
        let baseline = serde_json::from_str(&contents)
            .map_err(|error| format!("parse Test262 ratchet {}: {error}", path.display()))?;
        Self::from_json(&baseline)
    }

    pub fn from_json(baseline: &serde_json::Value) -> Result<Self, String> {
        if baseline["schema"] != RATCHET_SCHEMA_VERSION || baseline["engine"] != RATCHET_ENGINE {
            return Err("Test262 ratchet has an unsupported schema or engine".into());
        }
        let passes = baseline["passes"]
            .as_array()
            .ok_or_else(|| "Test262 ratchet has no pass set".to_string())?;
        let passes = passes
            .iter()
            .map(|path| {
                path.as_str().map(str::to_owned).ok_or_else(|| {
                    "Test262 ratchet pass set contains a non-string path".to_string()
                })
            })
            .collect::<Result<BTreeSet<_>, _>>()?;
        if passes.is_empty() {
            return Err("Test262 ratchet has an empty pass set".into());
        }
        Ok(Self { passes })
    }

    /// Scope selects expectations, including paths deleted since freezing.
    /// A focused run never treats expectations outside its scope as failures.
    pub fn regressions(
        &self,
        current_passes: &std::collections::HashSet<String>,
        in_scope: impl Fn(&str) -> bool,
    ) -> Vec<String> {
        self.passes
            .iter()
            .filter(|path| in_scope(path) && !current_passes.contains(*path))
            .cloned()
            .collect()
    }
}

pub struct RatchetResult {
    pub verdict: RatchetVerdict,
    pub regressions: Vec<String>,
}

/// The state this run left the expected pass set in; `name` is its spelling in the report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RatchetVerdict {
    NativeBaselineNotFrozen,
    SkippedPartial,
    Regressed,
    Clean,
    BaselineCreated,
    Incomplete,
    AwaitingBaseline,
}

impl RatchetVerdict {
    pub fn name(self) -> &'static str {
        match self {
            Self::NativeBaselineNotFrozen => "native-baseline-not-frozen",
            Self::SkippedPartial => "skipped_partial",
            Self::Regressed => "regressed",
            Self::Clean => "clean",
            Self::BaselineCreated => "baseline_created",
            Self::Incomplete => "incomplete",
            Self::AwaitingBaseline => "awaiting_baseline",
        }
    }
}

// Explicit planning assumption: no case processes or observed outcomes are created.
pub fn freeze_expected_pass_set(root: &Path, files: &[PathBuf]) -> Result<(), String> {
    let path = ratchet_path();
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
        "passes":files.iter().map(|path| relative_test_path(path, &root.join("test"))).collect::<Vec<_>>(),
    });
    write_json(path.clone(), &baseline)?;
    println!(
        "next expected pass set={} basis=user_assumption path={}",
        files.len(),
        path.display()
    );
    Ok(())
}

pub fn update_ratchet(
    root: &Path,
    files: &[PathBuf],
    outcomes: &[Result<(), String>],
    report: &StageReport,
    timeout: Duration,
    full_inventory: bool,
) -> Result<RatchetResult, String> {
    let path = ratchet_path();
    let accepted = report.failures.is_empty();
    let test_root = root.join("test");
    let waived = report
        .waived
        .iter()
        .map(|path| relative_test_path(path, &test_root))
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
pub fn update_ratchet_at(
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
            verdict: RatchetVerdict::SkippedPartial,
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
        .map(|(path, _outcome)| relative_test_path(path, test_root))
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

fn ratchet_verdict(regressed: bool, clean: bool, had_baseline: bool) -> RatchetVerdict {
    if regressed {
        RatchetVerdict::Regressed
    } else if clean && had_baseline {
        RatchetVerdict::Clean
    } else if clean {
        RatchetVerdict::BaselineCreated
    } else if had_baseline {
        RatchetVerdict::Incomplete
    } else {
        RatchetVerdict::AwaitingBaseline
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn focused_scope_detects_failed_and_deleted_expected_paths() {
        let baseline = PassSet::from_json(&serde_json::json!({
            "schema":1,"engine":"quench","passes":["Array/keep.js","Array/deleted.js","Array/failed.js","Promise/other.js"]
        })).unwrap();
        let current = HashSet::from(["Array/keep.js".into(), "Array/new.js".into()]);
        assert_eq!(
            baseline.regressions(&current, |path| path.starts_with("Array/")),
            ["Array/deleted.js", "Array/failed.js"]
        );
        assert_eq!(
            baseline.regressions(&current, |_| true),
            ["Array/deleted.js", "Array/failed.js", "Promise/other.js"]
        );
    }

    #[test]
    fn invalid_expectations_are_rejected_even_outside_a_selected_scope() {
        for baseline in [
            serde_json::json!({"schema":1,"engine":"legacy","passes":[]}),
            serde_json::json!({"schema":1,"engine":"quench"}),
            serde_json::json!({"schema":1,"engine":"quench","passes":[]}),
            serde_json::json!({"schema":1,"engine":"quench","passes":["keep.js",42]}),
        ] {
            assert!(PassSet::from_json(&baseline).is_err());
        }
    }
}
