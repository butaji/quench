//! Validates fixed-work reports and checkpoints against their pinned provenance.

use super::*;
use std::collections::BTreeSet;
use std::path::Path;

pub(super) fn validate_report(report: &Value, expected: Option<&Checkpoint>) -> Result<(), String> {
    validate_report_schema(report)?;
    let fixtures = report
        .get("fixtures")
        .and_then(Value::as_object)
        .ok_or_else(|| "report has no fixture map".to_string())?;
    validate_report_fixture_set(report, fixtures, expected)?;
    validate_report_engines(report)?;
    if let Some(expected) = expected {
        validate_report_provenance(report, expected)?;
    }
    validate_outputs_equal(fixtures)
}

fn validate_report_schema(report: &Value) -> Result<(), String> {
    if required_u64(report, "schema")? != FIXED_WORK_REPORT_SCHEMA
        || required_string(report, "measurement_mode")? != "fixed_work_diagnostic"
    {
        return Err("expected a schema-5 fixed-work diagnostic report".into());
    }
    Ok(())
}

/// Checks the fixture names of a report: an initial report holds exactly the pinned suite, and
/// a top-up report holds exactly one of its fixtures.
fn validate_report_fixture_set(
    report: &Value,
    fixtures: &serde_json::Map<String, Value>,
    expected: Option<&Checkpoint>,
) -> Result<(), String> {
    let fixture_names = fixture_name_set(fixtures)?;
    match expected {
        Some(_) => validate_top_up_fixtures(
            fixtures.len(),
            &fixture_names,
            &suite_fixture_names_from_inputs(report)?,
        ),
        None => validate_initial_fixtures(&fixture_names, &suite_fixture_names(report)?),
    }
}

/// The distinct fixture names of a report, which must be as many as its fixture keys.
fn fixture_name_set(fixtures: &serde_json::Map<String, Value>) -> Result<BTreeSet<String>, String> {
    let fixture_names = fixtures
        .keys()
        .filter_map(|key| Path::new(key).file_name()?.to_str().map(str::to_string))
        .collect::<BTreeSet<_>>();
    if fixture_names.len() != fixtures.len() {
        return Err("report contains an unknown fixture key".into());
    }
    Ok(fixture_names)
}

fn validate_initial_fixtures(
    fixture_names: &BTreeSet<String>,
    expected_fixtures: &BTreeSet<String>,
) -> Result<(), String> {
    if fixture_names != expected_fixtures {
        return Err("initial report must contain exactly the eight V8-v7 fixtures".into());
    }
    Ok(())
}

fn validate_top_up_fixtures(
    fixture_count: usize,
    fixture_names: &BTreeSet<String>,
    expected_fixtures: &BTreeSet<String>,
) -> Result<(), String> {
    if fixture_count != 1
        || fixture_names
            .iter()
            .any(|fixture| !expected_fixtures.contains(fixture))
    {
        return Err("a top-up report must contain exactly one V8-v7 fixture".into());
    }
    Ok(())
}

fn validate_report_engines(report: &Value) -> Result<(), String> {
    let engines = report
        .get("engines")
        .and_then(Value::as_array)
        .ok_or_else(|| "report has no engine list".to_string())?;
    for engine_name in [BASELINE_ENGINE, CANDIDATE_ENGINE] {
        if !engines
            .iter()
            .any(|engine| engine.get("name").and_then(Value::as_str) == Some(engine_name))
        {
            return Err(format!("report omits engine {engine_name}"));
        }
    }
    Ok(())
}

fn validate_outputs_equal(fixtures: &serde_json::Map<String, Value>) -> Result<(), String> {
    for fixture in fixtures.values() {
        if fixture.get("output_equal").and_then(Value::as_bool) != Some(true) {
            return Err("fixed-work report has an output mismatch".into());
        }
    }
    Ok(())
}

pub(super) fn validate_checkpoint(state: &Checkpoint) -> Result<(), String> {
    if checkpoint_policy_differs(state) {
        return Err("checkpoint policy differs from this tool's named guard policy".into());
    }
    validate_pinned_artifacts(state)?;
    validate_initial_report(state)?;
    for batch in &state.top_up_batches {
        validate_top_up_record(state, batch)?;
        if batch.state == BatchState::Complete {
            validate_completed_top_up(state, batch)?;
        }
    }
    Ok(())
}

/// Whether the checkpoint's guard policy differs from the policy this tool names.
fn checkpoint_policy_differs(state: &Checkpoint) -> bool {
    state.schema != CHECKPOINT_SCHEMA
        || state.minimum_clean_pairs != MIN_CLEAN_PAIRS
        || state.top_up_rounds != TOP_UP_ROUNDS
        || state.maximum_top_up_batches_per_fixture != MAX_TOP_UP_BATCHES_PER_FIXTURE
        || (state.instruction_aa_band_percent - INSTRUCTION_AA_BAND_PERCENT).abs() > f64::EPSILON
        || (state.maximum_rss_increase_percent - MAX_RSS_INCREASE_PERCENT).abs() > f64::EPSILON
}

fn validate_pinned_artifacts(state: &Checkpoint) -> Result<(), String> {
    for (path, expected_sha) in [
        (&state.initial_report.path, &state.initial_report.sha256),
        (
            &state.measurement_runner.path,
            &state.measurement_runner.sha256,
        ),
        (&state.baseline.path, &state.baseline.sha256),
        (&state.candidate.path, &state.candidate.sha256),
    ] {
        let actual = sha256(path)?;
        if &actual != expected_sha {
            return Err(format!("pinned artifact changed: {}", path.display()));
        }
    }
    Ok(())
}

fn validate_initial_report(state: &Checkpoint) -> Result<(), String> {
    let initial = read_json(&state.initial_report.path)?;
    validate_report(&initial, None)?;
    validate_report_provenance(&initial, state)
}

fn validate_top_up_record(state: &Checkpoint, batch: &TopUpBatch) -> Result<(), String> {
    if !checkpoint_fixture_names(state)?.contains(&batch.fixture)
        || batch.ordinal == 0
        || batch.ordinal > state.maximum_top_up_batches_per_fixture
        || batch.rounds != state.top_up_rounds
    {
        return Err("checkpoint contains an invalid top-up record".into());
    }
    Ok(())
}

fn validate_completed_top_up(state: &Checkpoint, batch: &TopUpBatch) -> Result<(), String> {
    let expected_sha = batch
        .report_sha256
        .as_ref()
        .ok_or_else(|| "completed top-up has no report hash".to_string())?;
    if sha256(&batch.report)? != *expected_sha {
        return Err(format!("top-up report changed: {}", batch.report.display()));
    }
    validate_report(&read_json(&batch.report)?, Some(state))
}

pub(super) fn validate_report_provenance(
    report: &Value,
    expected: &Checkpoint,
) -> Result<(), String> {
    let runner = report
        .get("measurement_runner")
        .ok_or_else(|| "report omits measurement runner identity".to_string())?;
    if required_string(runner, "sha256")? != expected.measurement_runner.sha256 {
        return Err("measurement runner SHA changed between report batches".into());
    }
    validate_pinned_engines(report, expected)?;
    if required_string(report, "source_revision")? != expected.source_revision
        || report.get("source_dirty").and_then(Value::as_bool) != Some(expected.source_dirty)
        || !report
            .get("corpus")
            .is_some_and(|corpus| same_corpus_checkout(corpus, &expected.corpus))
        || report.get("suite_inputs") != Some(&expected.suite_inputs)
    {
        return Err("source or corpus provenance changed between report batches".into());
    }
    Ok(())
}

/// The baseline and candidate engine executables of `report` are the pinned ones.
fn validate_pinned_engines(report: &Value, expected: &Checkpoint) -> Result<(), String> {
    let engines = report
        .get("engines")
        .and_then(Value::as_array)
        .ok_or_else(|| "report has no engine list".to_string())?;
    for (name, expected_identity) in [
        (BASELINE_ENGINE, &expected.baseline),
        (CANDIDATE_ENGINE, &expected.candidate),
    ] {
        let actual = engines
            .iter()
            .find(|engine| engine.get("name").and_then(Value::as_str) == Some(name))
            .ok_or_else(|| format!("report omits engine {name}"))?;
        if required_string(actual, "executable_sha256")? != expected_identity.sha256
            || *required_string(actual, "executable")? != expected_identity.path
        {
            return Err(format!(
                "pinned {name} executable changed between report batches"
            ));
        }
    }
    Ok(())
}

pub(super) fn engine_identity(report: &Value, name: &str) -> Result<EngineIdentity, String> {
    let engines = report
        .get("engines")
        .and_then(Value::as_array)
        .ok_or_else(|| "report has no engine list".to_string())?;
    let engine = engines
        .iter()
        .find(|engine| engine.get("name").and_then(Value::as_str) == Some(name))
        .ok_or_else(|| format!("report omits {name}"))?;
    Ok(EngineIdentity {
        path: PathBuf::from(required_string(engine, "executable")?),
        sha256: required_string(engine, "executable_sha256")?.to_string(),
    })
}

pub(super) fn fixture_source_path(
    state: &Checkpoint,
    fixture_name: &str,
) -> Result<PathBuf, String> {
    let report = read_json(&state.initial_report.path)?;
    fixture_record(&report, fixture_name)
        .and_then(|fixture| fixture.get("source"))
        .and_then(|source| source.get("path"))
        .and_then(Value::as_str)
        .map(PathBuf::from)
        .ok_or_else(|| format!("initial report omits source path for {fixture_name}"))
}

pub(super) fn checkpoint_fixture_names(state: &Checkpoint) -> Result<Vec<String>, String> {
    let report = read_json(&state.initial_report.path)?;
    Ok(suite_fixture_names(&report)?.into_iter().collect())
}

pub(super) fn suite_fixture_names(report: &Value) -> Result<BTreeSet<String>, String> {
    if report
        .get("corpus")
        .and_then(|corpus| corpus.get("fixture_set_matches"))
        .and_then(Value::as_bool)
        != Some(true)
    {
        return Err("report does not cover the pinned V8-v7 fixture set".into());
    }
    suite_fixture_names_from_inputs(report)
}

pub(super) fn suite_fixture_names_from_inputs(report: &Value) -> Result<BTreeSet<String>, String> {
    let suite_inputs = report
        .get("suite_inputs")
        .and_then(Value::as_array)
        .ok_or_else(|| "report has no suite input list".to_string())?;
    let mut fixtures = BTreeSet::new();
    for input in suite_inputs {
        let path = required_string(input, "path")?;
        let Some(name) = Path::new(path).file_name().and_then(|name| name.to_str()) else {
            return Err(format!("invalid suite input path: {path}"));
        };
        if name != "base.js" {
            fixtures.insert(name.to_string());
        }
    }
    if fixtures.is_empty() {
        return Err("suite input list has no benchmark fixtures".into());
    }
    Ok(fixtures)
}

pub(super) fn same_corpus_checkout(actual: &Value, expected: &Value) -> bool {
    ["pinned_revision", "checkout_revision", "checkout_clean"]
        .iter()
        .all(|field| actual.get(*field) == expected.get(*field))
}

pub(super) fn fixture_record<'a>(report: &'a Value, fixture_name: &str) -> Option<&'a Value> {
    report
        .get("fixtures")?
        .as_object()?
        .iter()
        .find(|(key, _)| {
            Path::new(key).file_name().and_then(|name| name.to_str()) == Some(fixture_name)
        })
        .map(|(_, fixture)| fixture)
}
