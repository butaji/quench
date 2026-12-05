//! One stage's run: adjudicating and tallying its cases in batches, and comparing it with the ratchet.

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    time::Duration,
};

use quench_test262::ratchet::{PassSet, relative_test_path};
use quench_test262::waivers::{Adjudication, Waivers};
use quench_test262::{ResolvedStage, discover_js_files};

use super::{Args, FailureFamily, MAX_CASES_PER_BATCH, run_batch};

/// The stage's files, narrowed by the `--filter` text when one was given.
pub(super) fn stage_files(
    stage: &ResolvedStage,
    stages: &[ResolvedStage],
    args: &Args,
) -> Result<Vec<PathBuf>, String> {
    let files = discover_js_files(&stage.root)?
        .into_iter()
        .filter(|file| stage.owns_file(file, stages));
    Ok(match args.filter.as_ref() {
        Some(needle) => files
            .filter(|path| path.to_string_lossy().contains(needle))
            .collect(),
        None => files.collect(),
    })
}

/// How each case of one stage is adjudicated and reported.
pub(super) struct Grading<'a> {
    pub(super) stage: &'a ResolvedStage,
    pub(super) test_root: PathBuf,
    pub(super) waivers: &'a Waivers,
    pub(super) max_failures: usize,
}

/// The tallies of one stage, accumulated across its batches.
#[derive(Default)]
pub(super) struct StageTally {
    pub(super) settled: HashSet<String>,
    pub(super) passed: usize,
    pub(super) waived: usize,
    pub(super) failed: usize,
    pub(super) failures: HashMap<String, FailureFamily>,
    failure_examples: usize,
}

/// Run one stage's files in batches, printing each batch and the stage's totals.
pub(super) fn run_stage_batches(
    grading: &Grading<'_>,
    files: &[PathBuf],
    executable: &Path,
    args: &Args,
    timeout: Duration,
    report_outcomes: &mut Vec<serde_json::Value>,
) -> Result<StageTally, String> {
    let mut tally = StageTally::default();
    let batch_count = files.len().div_ceil(MAX_CASES_PER_BATCH);
    for (batch_index, batch) in files.chunks(MAX_CASES_PER_BATCH).enumerate() {
        let before = (tally.passed, tally.waived, tally.failed);
        let outcomes = run_batch(executable, &args.root, batch, timeout)?;
        for (path, outcome) in batch.iter().zip(outcomes) {
            record_case(grading, &mut tally, report_outcomes, path, outcome);
        }
        println!(
            "stage {:>3} batch {:>3}/{:<3} passed={} waived={} failed={} total={}",
            grading.stage.id,
            batch_index + 1,
            batch_count,
            tally.passed - before.0,
            tally.waived - before.1,
            tally.failed - before.2,
            batch.len()
        );
    }
    println!(
        "stage {:>3}: {} passed={} waived={} failed={} total={}",
        grading.stage.id,
        grading.stage.path,
        tally.passed,
        tally.waived,
        tally.failed,
        tally.passed + tally.waived + tally.failed
    );
    Ok(tally)
}

/// Adjudicate and report one case; passes and failures exactly as waived settle the ratchet.
fn record_case(
    grading: &Grading<'_>,
    tally: &mut StageTally,
    report_outcomes: &mut Vec<serde_json::Value>,
    path: &Path,
    outcome: Result<(), String>,
) {
    let relative = relative_test_path(path, &grading.test_root);
    let adjudication = grading.waivers.adjudicate(&relative, &outcome);
    report_outcomes.push(quench_test262::reporting::case_outcome(
        relative.clone(),
        grading.stage.id.to_string(),
        &outcome,
        adjudication.waiver(),
    ));
    if outcome.is_ok() || adjudication.waiver().is_some() {
        tally.settled.insert(relative);
    }
    match adjudication {
        Adjudication::Pass => tally.passed += 1,
        Adjudication::Waived(_) => tally.waived += 1,
        Adjudication::Failed(reason) => {
            tally.failed += 1;
            let family = quench_test262::reporting::normalize_failure(&reason);
            let entry = tally.failures.entry(family).or_default();
            entry.count += 1;
            if tally.failure_examples < grading.max_failures {
                entry.examples.push(path.display().to_string());
                tally.failure_examples += 1;
            }
        }
    }
}

/// Compare the stage's settled cases with the baseline; true when the stage regressed.
pub(super) fn ratchet_regressed(
    baseline: Option<&PassSet>,
    stage: &ResolvedStage,
    stages: &[ResolvedStage],
    args: &Args,
    settled: &HashSet<String>,
) -> bool {
    let Some(baseline) = baseline else {
        return false;
    };
    let regressions = baseline.regressions(settled, |relative| {
        let path = args.root.join("test").join(relative);
        stage.owns_file(&path, stages)
            && args
                .filter
                .as_ref()
                .is_none_or(|needle| path.to_string_lossy().contains(needle))
    });
    println!(
        "stage {} ratchet regressions={}",
        stage.id,
        regressions.len()
    );
    if regressions.is_empty() {
        return false;
    }
    for path in regressions {
        eprintln!("  regression: {path}");
    }
    true
}
