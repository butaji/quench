//! Plans, runs and completes the fixed-work top-up batches of a checkpoint.

use super::*;
use std::fs;
use std::path::Path;
use std::process::{Command, ExitStatus};

pub(super) fn drive(checkpoint_path: &Path, mut state: Checkpoint) -> Result<(), String> {
    validate_checkpoint(&state)?;
    recover_planned_batches(checkpoint_path, &mut state)?;
    for fixture in checkpoint_fixture_names(&state)? {
        let Some(ordinal) = next_top_up_ordinal(&state, &fixture)? else {
            continue;
        };
        let batch_index = plan_top_up_batch(checkpoint_path, &mut state, &fixture, ordinal)?;
        execute_planned_batch(checkpoint_path, &mut state, batch_index)?;
    }

    persist(checkpoint_path, &mut state)?;
    let decision = make_decision(&state)?;
    write_decision(checkpoint_path, &decision)?;
    println!("{}", serde_json::to_string_pretty(&decision).unwrap());
    Ok(())
}

/// The ordinal of the next top-up batch of `fixture`, or none when its decision needs no
/// batch or its batch budget is spent.
fn next_top_up_ordinal(state: &Checkpoint, fixture: &str) -> Result<Option<usize>, String> {
    let pairs = fixture_pairs(state, fixture)?;
    let decision = decide_fixture(state, &pairs);
    let used_batches = state
        .top_up_batches
        .iter()
        .filter(|batch| batch.fixture == fixture)
        .count();
    if !fixture_needs_top_up(&decision) || used_batches >= state.maximum_top_up_batches_per_fixture
    {
        return Ok(None);
    }
    Ok(Some(used_batches + 1))
}

/// Records a planned batch of `fixture` as the newest one and returns its index.
fn plan_top_up_batch(
    checkpoint_path: &Path,
    state: &mut Checkpoint,
    fixture: &str,
    ordinal: usize,
) -> Result<usize, String> {
    let output = top_up_report_path(checkpoint_path, fixture, ordinal);
    let batch = TopUpBatch {
        fixture: fixture.to_string(),
        ordinal,
        rounds: state.top_up_rounds,
        report: output,
        state: BatchState::Planned,
        report_sha256: None,
        runner_exit_code: None,
    };
    if let Some(parent) = batch.report.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("cannot create top-up directory: {error}"))?;
    }
    state.top_up_batches.push(batch);
    persist(checkpoint_path, state)?;
    Ok(state.top_up_batches.len() - 1)
}

pub(super) fn execute_planned_batch(
    checkpoint_path: &Path,
    state: &mut Checkpoint,
    batch_index: usize,
) -> Result<(), String> {
    let batch = state
        .top_up_batches
        .get(batch_index)
        .cloned()
        .ok_or_else(|| "invalid top-up batch index".to_string())?;
    if batch.state == BatchState::Complete {
        return Ok(());
    }
    if batch.report.exists() {
        return complete_batch(checkpoint_path, state, batch_index);
    }

    let status = run_measurement_batch(state, &batch)?;
    state.top_up_batches[batch_index].runner_exit_code = status.code();
    persist(checkpoint_path, state)?;
    if !batch.report.is_file() {
        return Err(format!(
            "runner exited {status} without writing {}",
            batch.report.display()
        ));
    }
    complete_batch(checkpoint_path, state, batch_index)
}

/// Runs the pinned measurement runner for one top-up batch, once its runner is verified.
fn run_measurement_batch(state: &Checkpoint, batch: &TopUpBatch) -> Result<ExitStatus, String> {
    let fixture_path = fixture_source_path(state, &batch.fixture)?;
    let runner = &state.measurement_runner.path;
    let actual_runner_sha = sha256(runner)?;
    if actual_runner_sha != state.measurement_runner.sha256 {
        return Err(format!(
            "pinned measurement runner changed: expected {}, found {}",
            state.measurement_runner.sha256, actual_runner_sha
        ));
    }
    Command::new(runner)
        .arg(&fixture_path)
        .args(["--fixed-work", "--runs"])
        .arg(batch.rounds.to_string())
        .args(["--timeout-ms"])
        .arg(state.timeout_ms.to_string())
        .args(["--quench"])
        .arg(&state.baseline.path)
        .args(["--quench-peer"])
        .arg(&state.candidate.path)
        .args(["--out"])
        .arg(&batch.report)
        .status()
        .map_err(|error| format!("cannot run pinned benchmark runner: {error}"))
}

pub(super) fn fixture_needs_top_up(decision: &FixtureDecision) -> bool {
    decision.classification == "inconclusive"
}

pub(super) fn complete_batch(
    checkpoint_path: &Path,
    state: &mut Checkpoint,
    batch_index: usize,
) -> Result<(), String> {
    let batch = state
        .top_up_batches
        .get(batch_index)
        .cloned()
        .ok_or_else(|| "invalid top-up batch index".to_string())?;
    let report_sha256 = sha256(&batch.report)?;
    let report = read_json(&batch.report)?;
    validate_report(&report, Some(state))?;
    validate_top_up_report(&report, state, &batch)?;
    let batch = state
        .top_up_batches
        .get_mut(batch_index)
        .ok_or_else(|| "invalid top-up batch index".to_string())?;
    batch.report_sha256 = Some(report_sha256);
    batch.state = BatchState::Complete;
    persist(checkpoint_path, state)?;
    write_decision(checkpoint_path, &make_decision(state)?)
}

/// Checks that a top-up report covers its batch's fixture with the batch's round count and the
/// fixture input pinned by the checkpoint.
fn validate_top_up_report(
    report: &Value,
    state: &Checkpoint,
    batch: &TopUpBatch,
) -> Result<(), String> {
    if required_u64(report, "rounds_requested")? != batch.rounds as u64 {
        return Err(format!("top-up round count changed for {}", batch.fixture));
    }
    let fixture = fixture_record(report, &batch.fixture)
        .ok_or_else(|| format!("top-up report omits {}", batch.fixture))?;
    if !fixture
        .get("output_equal")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        return Err(format!("top-up output mismatch for {}", batch.fixture));
    }
    let expected_source = fixture_source_path(state, &batch.fixture)?;
    let actual_source = fixture
        .get("source")
        .and_then(|source| source.get("path"))
        .and_then(Value::as_str)
        .map(PathBuf::from)
        .ok_or_else(|| format!("top-up omits source artifact for {}", batch.fixture))?;
    if actual_source != expected_source {
        return Err(format!(
            "top-up fixture input changed for {}",
            batch.fixture
        ));
    }
    Ok(())
}

pub(super) fn recover_planned_batches(
    checkpoint_path: &Path,
    state: &mut Checkpoint,
) -> Result<(), String> {
    for index in 0..state.top_up_batches.len() {
        if state.top_up_batches[index].state == BatchState::Planned
            && state.top_up_batches[index].report.exists()
        {
            complete_batch(checkpoint_path, state, index)?;
        }
    }
    Ok(())
}

pub(super) fn checkpoint_from_report(
    report_path: &Path,
    report: &Value,
    change_kind: ChangeKind,
) -> Result<Checkpoint, String> {
    let runner = report
        .get("measurement_runner")
        .ok_or_else(|| "report is missing measurement_runner".to_string())?;
    let baseline = engine_identity(report, BASELINE_ENGINE)?;
    let candidate = engine_identity(report, CANDIDATE_ENGINE)?;
    let timeout_ms = required_u64(report, "timeout_ms")?;
    let initial_report = initial_report_identity(report_path)?;
    let checkpoint = Checkpoint {
        schema: CHECKPOINT_SCHEMA,
        created_unix_ns: 0,
        updated_unix_ns: 0,
        change_kind,
        minimum_clean_pairs: MIN_CLEAN_PAIRS,
        top_up_rounds: TOP_UP_ROUNDS,
        maximum_top_up_batches_per_fixture: MAX_TOP_UP_BATCHES_PER_FIXTURE,
        instruction_aa_band_percent: INSTRUCTION_AA_BAND_PERCENT,
        maximum_rss_increase_percent: MAX_RSS_INCREASE_PERCENT,
        measurement_runner: runner_identity(runner)?,
        baseline,
        candidate,
        timeout_ms,
        source_revision: required_string(report, "source_revision")?.to_string(),
        source_dirty: report_flag(report, "source_dirty")?,
        corpus: report_value(report, "corpus", "report is missing corpus identity")?,
        suite_inputs: report_value(
            report,
            "suite_inputs",
            "report is missing suite input identities",
        )?,
        initial_report,
        top_up_batches: Vec::new(),
    };
    validate_checkpoint(&checkpoint)?;
    Ok(checkpoint)
}

/// The measurement runner that a report names, by path and hash.
fn runner_identity(runner: &Value) -> Result<FileIdentity, String> {
    Ok(FileIdentity {
        path: required_path(runner, "path")?,
        sha256: required_string(runner, "sha256")?.to_string(),
    })
}

/// The canonical path of the initial report and the hash of its bytes.
fn initial_report_identity(report_path: &Path) -> Result<FileIdentity, String> {
    Ok(FileIdentity {
        path: report_path
            .canonicalize()
            .map_err(|error| format!("cannot resolve report {}: {error}", report_path.display()))?,
        sha256: sha256(report_path)?,
    })
}

/// The boolean `field` of the report, which the report must carry.
fn report_flag(report: &Value, field: &str) -> Result<bool, String> {
    report
        .get(field)
        .and_then(Value::as_bool)
        .ok_or_else(|| format!("report is missing {field}"))
}

/// A copy of the report's `field`, or the `missing` message when the report lacks it.
fn report_value(report: &Value, field: &str, missing: &str) -> Result<Value, String> {
    report
        .get(field)
        .cloned()
        .ok_or_else(|| missing.to_string())
}
