//! Classifies each fixture from its paired samples and assembles the decision report.

use super::*;

pub(super) fn make_decision(state: &Checkpoint) -> Result<DecisionReport<'_>, String> {
    validate_checkpoint(state)?;
    let reports = report_paths(state);
    let mut decisions = BTreeMap::new();
    for fixture in checkpoint_fixture_names(state)? {
        let pairs = fixture_pairs(state, &fixture)?;
        decisions.insert(fixture, decide_fixture(state, &pairs));
    }
    let pending_fixtures = decisions
        .iter()
        .filter(|(_, decision)| decision.classification == "inconclusive")
        .map(|(fixture, _)| fixture.clone())
        .collect::<Vec<_>>();
    let all_fixtures_classified = pending_fixtures.is_empty();
    let overall = if decisions.values().any(|fixture| {
        fixture.classification == "regression" || fixture.max_rss.status == "over_budget"
    }) {
        "rejected"
    } else if decisions.values().all(|fixture| {
        matches!(
            fixture.classification.as_str(),
            "cycles" | "instructions_only"
        ) && fixture.max_rss.status == "within_budget"
    }) {
        "passed"
    } else {
        "inconclusive"
    };
    Ok(DecisionReport {
        schema: CHECKPOINT_SCHEMA,
        checkpoint: state,
        reports,
        fixtures: decisions,
        pending_fixtures,
        all_fixtures_classified,
        overall: overall.to_string(),
    })
}

pub(super) fn decide_fixture(state: &Checkpoint, pairs: &[Pair]) -> FixtureDecision {
    let (cycles, instructions, rss) = metric_decisions(state, pairs);
    let classification = fixture_classification(state, &cycles, &instructions);

    FixtureDecision {
        clean_pairs: pairs.iter().filter(|pair| pair.clean).count(),
        valid_pairs: pairs
            .iter()
            .filter(|pair| pair.cycle_percent.is_some())
            .count(),
        cycles,
        instructions,
        max_rss: rss,
        classification: classification.to_string(),
    }
}

/// The cycle, instruction and RSS decisions of a fixture, each over its own valid pairs.
fn metric_decisions(
    state: &Checkpoint,
    pairs: &[Pair],
) -> (MetricDecision, MetricDecision, MetricDecision) {
    let clean_cycles = pairs
        .iter()
        .filter(|pair| pair.clean)
        .filter_map(|pair| pair.cycle_percent)
        .collect::<Vec<_>>();
    let valid_instructions = pairs
        .iter()
        .filter_map(|pair| pair.instruction_percent)
        .collect::<Vec<_>>();
    let valid_rss = pairs
        .iter()
        .filter_map(|pair| pair.rss_percent)
        .collect::<Vec<_>>();
    let cycles = cycle_decision(state, &clean_cycles);
    let instructions = metric_decision(
        &valid_instructions,
        Some(state.instruction_aa_band_percent),
        "insufficient_instruction_pairs",
        false,
    );
    let rss = metric_decision(
        &valid_rss,
        Some(state.maximum_rss_increase_percent),
        "insufficient_rss_pairs",
        false,
    );
    (cycles, instructions, rss)
}

/// The cycle decision of a fixture, which is inconclusive without enough clean pairs.
fn cycle_decision(state: &Checkpoint, clean_cycles: &[f64]) -> MetricDecision {
    let mut cycles = metric_decision(clean_cycles, None, "no_clean_pairs", true);
    if clean_cycles.len() < state.minimum_clean_pairs {
        cycles.status = "insufficient_clean_pairs".to_string();
    }
    cycles
}

/// The class of a fixture: cycles decide it when clean pairs suffice, and a semantically
/// neutral change may instead rest on instruction counts alone.
fn fixture_classification(
    state: &Checkpoint,
    cycles: &MetricDecision,
    instructions: &MetricDecision,
) -> &'static str {
    if cycles.samples >= state.minimum_clean_pairs {
        if cycles.status == "regression" {
            "regression"
        } else {
            "cycles"
        }
    } else if state.change_kind == ChangeKind::SemanticNeutralMetadataOrDispatch
        && instructions.samples >= MIN_INSTRUCTION_FALLBACK_PAIRS
        && instructions
            .median_percent
            .is_some_and(|median| median <= state.instruction_aa_band_percent)
    {
        "instructions_only"
    } else {
        "inconclusive"
    }
}

pub(super) fn metric_decision(
    values: &[f64],
    upper_limit: Option<f64>,
    empty_status: &str,
    include_paired_interval: bool,
) -> MetricDecision {
    let interval = include_paired_interval
        .then(|| bootstrap_interval(values))
        .flatten();
    let median = median(values);
    let status = match (median, interval, upper_limit) {
        (None, _, _) => empty_status.to_string(),
        (Some(value), _, Some(limit)) if value > limit => "over_budget".to_string(),
        (Some(_), Some(bounds), Some(limit)) if bounds[0] > limit => "over_budget".to_string(),
        (Some(_), Some(bounds), Some(limit)) if bounds[1] <= limit => "within_budget".to_string(),
        (Some(value), _, Some(limit)) if value <= limit => "within_budget".to_string(),
        (Some(_), Some(bounds), None) if bounds[0] > 0.0 => "regression".to_string(),
        (Some(_), _, None) => "no_detected_regression".to_string(),
        _ => "inconclusive".to_string(),
    };
    MetricDecision {
        median_percent: median,
        interval_95_percent: interval,
        samples: values.len(),
        status,
    }
}

pub(super) fn fixture_pairs(state: &Checkpoint, fixture_name: &str) -> Result<Vec<Pair>, String> {
    let mut pairs = Vec::new();
    for report_path in report_paths(state) {
        let report = read_json(&report_path.path)?;
        if report_path.path == state.initial_report.path {
            validate_report(&report, None)?;
            validate_report_provenance(&report, state)?;
        } else {
            validate_report(&report, Some(state))?;
        }
        let Some(fixture) = fixture_record(&report, fixture_name) else {
            continue;
        };
        if !fixture
            .get("output_equal")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            return Err(format!("engine output mismatch for {fixture_name}"));
        }
        let rounds = fixture
            .get("rounds")
            .and_then(Value::as_array)
            .ok_or_else(|| format!("report has no rounds for {fixture_name}"))?;
        for round in rounds {
            if let Some(pair) = pair_from_round(round)? {
                pairs.push(pair);
            }
        }
    }
    Ok(pairs)
}

pub(super) fn pair_from_round(round: &Value) -> Result<Option<Pair>, String> {
    let samples = round
        .get("samples")
        .ok_or_else(|| "round is missing samples".to_string())?;
    let setup = round
        .get("setup_only_samples")
        .ok_or_else(|| "round is missing setup_only_samples".to_string())?;
    let Some(round_samples) = engine_round_samples(samples, setup) else {
        return Ok(None);
    };
    if !round_samples.iter().all(|sample| sample_valid(sample)) {
        return Ok(None);
    }
    let clean = round_samples.iter().all(|sample| sample_clean(sample));
    let [base_work, candidate_work, base_setup, candidate_setup] = round_samples;
    let cycles = relative_marginal_percent(
        base_work,
        candidate_work,
        base_setup,
        candidate_setup,
        "cycles",
    );
    let instructions = relative_marginal_percent(
        base_work,
        candidate_work,
        base_setup,
        candidate_setup,
        "instructions",
    );
    let rss_percent = rss_increase_percent(base_work, candidate_work);
    if cycles.is_none() && instructions.is_none() && rss_percent.is_none() {
        return Ok(None);
    }
    Ok(Some(Pair {
        clean,
        cycle_percent: cycles,
        instruction_percent: instructions,
        rss_percent,
    }))
}

/// The work and setup samples of the baseline and candidate engines, in that order, when a
/// round holds all four.
fn engine_round_samples<'a>(samples: &'a Value, setup: &'a Value) -> Option<[&'a Value; 4]> {
    Some([
        samples.get(BASELINE_ENGINE)?,
        samples.get(CANDIDATE_ENGINE)?,
        setup.get(BASELINE_ENGINE)?,
        setup.get(CANDIDATE_ENGINE)?,
    ])
}

/// The percentage by which the candidate's peak RSS exceeds the baseline's.
fn rss_increase_percent(baseline_work: &Value, candidate_work: &Value) -> Option<f64> {
    sample_metric(baseline_work, "peak_rss_bytes")
        .zip(sample_metric(candidate_work, "peak_rss_bytes"))
        .filter(|(base, _)| *base > 0.0)
        .map(|(base, candidate)| PERCENT_TOTAL * (candidate / base - 1.0))
}

pub(super) fn relative_marginal_percent(
    baseline_work: &Value,
    candidate_work: &Value,
    baseline_setup: &Value,
    candidate_setup: &Value,
    field: &str,
) -> Option<f64> {
    let baseline_work = sample_metric(baseline_work, field)?;
    let candidate_work = sample_metric(candidate_work, field)?;
    let baseline_setup = sample_metric(baseline_setup, field)?;
    let candidate_setup = sample_metric(candidate_setup, field)?;
    let baseline_marginal = baseline_work - baseline_setup;
    let candidate_marginal = candidate_work - candidate_setup;
    (baseline_marginal > 0.0)
        .then(|| PERCENT_TOTAL * (candidate_marginal / baseline_marginal - 1.0))
}

pub(super) fn sample_metric(sample: &Value, field: &str) -> Option<f64> {
    sample
        .get(field)?
        .as_f64()
        .filter(|value| value.is_finite())
}

pub(super) fn sample_valid(sample: &Value) -> bool {
    sample.get("status").and_then(Value::as_i64) == Some(0)
        && sample.get("timed_out").and_then(Value::as_bool) == Some(false)
        && sample_metric(sample, "peak_rss_bytes").is_some_and(|rss| rss > 0.0)
        && sample_metric(sample, "cycles").is_some()
        && sample_metric(sample, "instructions").is_some()
}

pub(super) fn sample_clean(sample: &Value) -> bool {
    sample
        .get("contention")
        .and_then(|contention| contention.get("clean"))
        .and_then(Value::as_bool)
        == Some(true)
        && sample
            .get("contention")
            .and_then(|contention| contention.get("checks_complete"))
            .and_then(Value::as_bool)
            == Some(true)
}
