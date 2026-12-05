//! The run-all JSON report: grading tallies, per-case records and the run's provenance.

use std::{
    collections::BTreeMap,
    env, fs,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

use quench_runtime::ExecutionMode;
use quench_test262::ratchet::{RATCHET_ENGINE, relative_test_path as report_path};
use quench_test262::reporting::{case_outcome, normalize_failure};
use quench_test262::waivers::{Adjudication, Waivers};
use quench_test262::{ResolvedStage, StageReport, TestMetadata, execution_mode_name, worker_jobs};

use super::RatchetResult;
use super::cases::aot_serial_source_bytes;

const DEFAULT_REPORT: &str = "target/test262-report.json";
const DEFAULT_AOT_REPORT: &str = "target/test262-report-aot.json";
const DEFAULT_AOT_DYNAMIC_REPORT: &str = "target/test262-report-aot-dynamic.json";
const METADATA_TEST_BASENAMES: [&str; 4] = [
    "name.js",
    "length.js",
    "prop-desc.js",
    "not-a-constructor.js",
];

/// Per-stage tallies: total cases, passed cases, and failure counts by normalized reason.
type StageCounts = BTreeMap<String, (usize, usize, BTreeMap<String, usize>)>;

/// Variant outcome counts and native-unit totals summed over every case record.
#[derive(Default)]
struct VariantTotals {
    counts: BTreeMap<String, usize>,
    native_units: u64,
    native_functions: u64,
    native_object_bytes: u64,
    native_rejections: u64,
}

/// Raw counts plus the outcomes the run rejects after Node waivers.
pub(super) fn collect_report(
    files: &[PathBuf],
    outcomes: &[Result<(), String>],
    waivers: &Waivers,
    test_root: &Path,
) -> StageReport {
    let mut report = StageReport::default();
    for (path, outcome) in files.iter().zip(outcomes) {
        report.total += 1;
        if outcome.is_ok() {
            report.passed += 1;
        } else {
            report.failed += 1;
        }
        match waivers.adjudicate(&report_path(path, test_root), outcome) {
            Adjudication::Pass => {}
            Adjudication::Waived(_) => report.waived.push(path.clone()),
            Adjudication::Failed(reason) => report.failures.push((path.clone(), reason)),
        }
    }
    report
}

#[allow(clippy::too_many_arguments)]
pub(super) fn write_report(
    report: &StageReport,
    discovered: usize,
    root: &Path,
    stages: &[ResolvedStage],
    files: &[PathBuf],
    outcomes: &[Result<(), String>],
    waivers: &Waivers,
    ratchet: &RatchetResult,
    timeout: Duration,
    mode: ExecutionMode,
    dynamic_source: bool,
) -> Result<(), String> {
    let test_root = root.join("test");
    let (records, stage_counts) = case_records(root, files, outcomes, stages, waivers, &test_root);
    let variants = variant_totals(&records);
    let (families, metadata_families) = failure_families(report);
    let document = serde_json::json!({
        "schema": 1,
        "engine": RATCHET_ENGINE,
        "provenance": provenance(root, mode, timeout)?,
        "variant_counts": variants.counts,
        "native_qualification": native_qualification(mode, dynamic_source, &variants),
        "discovered": discovered,
        "total": report.total,
        "passed": report.passed,
        "failed": report.failed,
        "waived": report.waived.len(),
        "failures": failures_json(report, &test_root),
        "families": families,
        "metadata_families": metadata_families,
        "stages": stage_summaries(stage_counts),
        "outcomes": records,
        "ratchet": ratchet.verdict,
        "regressions": ratchet.regressions,
    });
    write_json(report_destination(mode, dynamic_source), &document)
}

/// The report path: `TEST262_REPORT` when set, else the default for the execution mode.
fn report_destination(mode: ExecutionMode, dynamic_source: bool) -> PathBuf {
    let default_report = match mode {
        ExecutionMode::Interpreted => DEFAULT_REPORT.to_string(),
        ExecutionMode::Compiled => {
            format!("target/test262-report-{}.json", execution_mode_name(mode))
        }
        ExecutionMode::NativeOnly if dynamic_source => DEFAULT_AOT_DYNAMIC_REPORT.to_string(),
        ExecutionMode::NativeOnly => DEFAULT_AOT_REPORT.to_string(),
    };
    env::var_os("TEST262_REPORT")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(default_report))
}

/// One JSON record per case, with the stage tallies accumulated while the records are built.
fn case_records(
    root: &Path,
    files: &[PathBuf],
    outcomes: &[Result<(), String>],
    stages: &[ResolvedStage],
    waivers: &Waivers,
    test_root: &Path,
) -> (Vec<serde_json::Value>, StageCounts) {
    let mut stage_counts = StageCounts::new();
    let records: Vec<serde_json::Value> = files
        .iter()
        .zip(outcomes)
        .map(|(path, outcome)| {
            let stage = stage_for(path, stages);
            let counts = stage_counts.entry(stage.clone()).or_default();
            counts.0 += 1;
            match outcome {
                Ok(()) => counts.1 += 1,
                Err(reason) => *counts.2.entry(normalize_failure(reason)).or_default() += 1,
            }
            let relative = report_path(path, test_root);
            let waiver = waivers.adjudicate(&relative, outcome).waiver();
            let mut record = case_outcome(relative, stage, outcome, waiver);
            record["variants"] = variant_records(root, path, outcome);
            record
        })
        .collect();
    (records, stage_counts)
}

/// The variant rows of one case: its variant report when one was written, else not-completed rows.
fn variant_records(root: &Path, path: &Path, outcome: &Result<(), String>) -> serde_json::Value {
    quench_test262::reporting::variant_report_path(root, path)
        .and_then(|report| fs::read(report).ok())
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        .unwrap_or_else(|| {
            let metadata = fs::read_to_string(path)
                .ok()
                .and_then(|source| TestMetadata::parse(&source).ok());
            serde_json::json!(
                metadata
                    .map(|metadata| metadata
                        .variants()
                        .into_iter()
                        .map(|variant| serde_json::json!({
                            "variant": variant.name(),
                            "outcome": "not_completed",
                            "reason": outcome.as_ref().err(),
                        }))
                        .collect::<Vec<_>>())
                    .unwrap_or_default()
            )
        })
}

fn variant_totals(records: &[serde_json::Value]) -> VariantTotals {
    let mut totals = VariantTotals::default();
    for record in records {
        for variant in record["variants"].as_array().into_iter().flatten() {
            *totals
                .counts
                .entry(
                    variant["outcome"]
                        .as_str()
                        .unwrap_or("not_completed")
                        .into(),
                )
                .or_default() += 1;
            totals.native_rejections += variant["native_rejections"].as_u64().unwrap_or(0);
            for unit in variant["native_units"].as_array().into_iter().flatten() {
                totals.native_units += 1;
                totals.native_functions += unit["functions"].as_u64().unwrap_or(0);
                totals.native_object_bytes += unit["object_bytes"].as_u64().unwrap_or(0);
            }
        }
    }
    totals
}

fn native_qualification(
    mode: ExecutionMode,
    dynamic_source: bool,
    totals: &VariantTotals,
) -> Option<serde_json::Value> {
    (mode == ExecutionMode::NativeOnly).then(|| {
        serde_json::json!({
            "units": totals.native_units,
            "functions": totals.native_functions,
            "object_bytes": totals.native_object_bytes,
            "capability_rejections": totals.native_rejections,
            "compiler_present_in_host": true,
            "separately_linked_executables": false,
            "dynamic_source": dynamic_source,
        })
    })
}

fn failures_json(report: &StageReport, test_root: &Path) -> Vec<serde_json::Value> {
    report
        .failures
        .iter()
        .map(|(path, reason)| {
            serde_json::json!({
                "path": report_path(path, test_root),
                "reason": reason,
            })
        })
        .collect()
}

/// Failure counts by normalized reason, and by the metadata-test basename they cluster under.
fn failure_families(report: &StageReport) -> (BTreeMap<String, usize>, BTreeMap<String, usize>) {
    let mut families = BTreeMap::<String, usize>::new();
    let mut metadata_families = BTreeMap::<String, usize>::new();
    for (path, reason) in &report.failures {
        *families.entry(normalize_failure(reason)).or_default() += 1;
        if let Some(basename) = metadata_test_basename(path) {
            *metadata_families.entry(basename).or_default() += 1;
        }
    }
    (families, metadata_families)
}

fn stage_summaries(stage_counts: StageCounts) -> BTreeMap<String, serde_json::Value> {
    stage_counts
        .into_iter()
        .map(|(stage, (total, passed, families))| {
            (
                stage,
                serde_json::json!({
                    "total": total,
                    "passed": passed,
                    "failed": total - passed,
                    "families": families,
                }),
            )
        })
        .collect()
}

/// Where and how this run was produced: revisions, binary, host and limits.
fn provenance(
    root: &Path,
    mode: ExecutionMode,
    timeout: Duration,
) -> Result<serde_json::Value, String> {
    let binary =
        env::current_exe().map_err(|error| format!("runner executable lookup failed: {error}"))?;
    let (source_revision, source_dirty) = source_provenance();
    let test262_revision = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["rev-parse", "HEAD"])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned());
    Ok(serde_json::json!({
        "test262_revision": test262_revision,
        "source_revision": source_revision,
        "source_dirty": source_dirty,
        "binary": binary,
        "host": format!("{}-{}", env::consts::OS, env::consts::ARCH),
        "timeout_ms": timeout.as_millis(),
        "jobs": worker_jobs(),
        "aot_serial_source_bytes": if mode == ExecutionMode::NativeOnly { aot_serial_source_bytes()? } else { None },
        "execution_mode": execution_mode_name(mode),
    }))
}

pub(super) fn metadata_test_basename(path: &Path) -> Option<String> {
    let basename = path.file_name()?.to_str()?;
    METADATA_TEST_BASENAMES
        .contains(&basename)
        .then(|| basename.to_owned())
}

fn stage_for(path: &Path, stages: &[ResolvedStage]) -> String {
    stages
        .iter()
        .find(|stage| stage.owns_file(path, stages))
        .map_or_else(|| "unassigned".into(), |stage| stage.id.to_string())
}

pub(super) fn source_provenance() -> (String, bool) {
    let revision = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
        .unwrap_or_else(|| "unknown".into());
    let dirty = Command::new("git")
        .args(["status", "--porcelain", "--untracked-files=no"])
        .output()
        .ok()
        .is_none_or(|output| !output.status.success() || !output.stdout.is_empty());
    (revision, dirty)
}

pub(super) fn write_json(path: PathBuf, value: &serde_json::Value) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("create {}: {error}", parent.display()))?;
    }
    let temporary = path.with_extension("tmp");
    fs::write(&temporary, format!("{value}\n"))
        .map_err(|error| format!("write {}: {error}", temporary.display()))?;
    fs::rename(&temporary, &path).map_err(|error| {
        format!(
            "replace Test262 report {} with {}: {error}",
            path.display(),
            temporary.display()
        )
    })
}
