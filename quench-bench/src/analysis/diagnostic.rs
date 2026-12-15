use super::input::{FixtureInput, SampleInput, SuiteInput};
use super::report::{
    BootstrapMethod, DiagnosticAnalysisReport, DiagnosticFixtureAnalysis, DiagnosticMetricAnalysis,
    DiagnosticPairAnalysis,
};
use super::rounds::{
    EngineSamples, check_exit, collect_rounds, engine_medians, fixture_sha256, peak_rss,
};
use super::stats::{derive_seed, median_log_ratio, paired_bootstrap_log_ratio_interval};
use crate::stats::median;
use super::{
    BOOTSTRAP_REPLICATES, DiagnosticAbConfig, analyzed_input, corpus_revision,
    diagnostic_ab_engines, emit, engine_provenance,
};
use crate::jetstream::semantic_output;
use crate::now_ns;
use std::collections::BTreeMap;
use std::path::Path;

pub(super) fn run_diagnostic_ab_analysis(
    input: &SuiteInput,
    input_path: &Path,
    output_path: Option<&Path>,
    config: DiagnosticAbConfig,
) -> Result<(), String> {
    let (input_report_sha256, quench_bench_binary) = analyzed_input(input_path)?;
    let (fixture_name, fixture_analysis) = selected_fixture(input, config)?;
    let corpus_revision = corpus_revision(input)?;
    let report = DiagnosticAnalysisReport {
        schema: 1,
        report_kind: config.report_kind,
        created_unix_ns: now_ns(),
        input_report_path: input_path.display().to_string(),
        input_report_sha256,
        suite: input.suite,
        jit_mode: input.jit_mode,
        quench_bench_binary,
        source_revision: input.source_revision.clone(),
        source_dirty: input.source_dirty,
        corpus_revision,
        timeout_ms: input.timeout_ms,
        host: input.host.clone(),
        engine_provenance: engine_provenance(input, &diagnostic_ab_engines(config)),
        rounds_per_fixture: input.rounds_requested,
        analysis_runtime: format!("quench-bench Rust analyzer; {}", input.host.rustc),
        suite_inputs: input.suite_inputs.clone(),
        bootstrap: BootstrapMethod::new(
            "resample matching round indices jointly for candidate and reference",
            "exp(median(log(candidate / reference)))",
        ),
        fixtures: BTreeMap::from([(fixture_name, fixture_analysis)]),
        qualified: false,
    };
    let bytes = serde_json::to_vec_pretty(&report)
        .map_err(|error| format!("cannot encode diagnostic analysis report: {error}"))?;
    emit(&bytes, output_path)?;
    eprintln!("diagnostic A/B analysis emitted; qualification is always false");
    Ok(())
}

/// The one fixture a diagnostic report carries, analysed, with its file name.
fn selected_fixture(
    input: &SuiteInput,
    config: DiagnosticAbConfig,
) -> Result<(String, DiagnosticFixtureAnalysis), String> {
    let fixture_path = input.fixtures.keys().next().expect("validated one fixture");
    let fixture = input
        .fixtures
        .get(fixture_path)
        .expect("validated fixture key");
    let fixture_name = Path::new(fixture_path)
        .file_name()
        .and_then(|name| name.to_str())
        .expect("validated fixture name");
    let analysis =
        analyze_diagnostic_ab_fixture(fixture_path, fixture, input.rounds_requested, config)?;
    Ok((fixture_name.to_string(), analysis))
}

pub(super) fn analyze_diagnostic_ab_fixture(
    path: &str,
    fixture: &FixtureInput,
    requested_rounds: usize,
    config: DiagnosticAbConfig,
) -> Result<DiagnosticFixtureAnalysis, String> {
    if !fixture.valid || !fixture.output_equal || !fixture.unsupported_engines.is_empty() {
        return Err(format!("{path} is invalid or engine outputs differ"));
    }
    let input_sha256 = fixture_sha256(path, fixture)?;
    if requested_rounds < config.minimum_rounds || fixture.rounds.len() != requested_rounds {
        return Err(format!(
            "{path} must contain all requested matching rounds (at least {})",
            config.minimum_rounds
        ));
    }
    let engines = diagnostic_ab_engines(config);
    let mut expected_output = None;
    let (raw_rounds, samples) =
        collect_rounds(path, &fixture.rounds, &engines, |index, engine, sample| {
            diagnostic_sample(path, index, engine, sample, &mut expected_output)
        })?;
    let medians = engine_medians(&samples);
    let comparisons = diagnostic_comparisons(path, &samples, config);
    Ok(DiagnosticFixtureAnalysis {
        input_sha256,
        paired_rounds: requested_rounds,
        raw_rounds,
        engine_medians: medians,
        comparisons,
        qualified: false,
    })
}

/// Validates one diagnostic sample: it exits cleanly, prints output equal to every other
/// engine's, and its score matches that output.
fn diagnostic_sample(
    path: &str,
    index: usize,
    engine: &str,
    sample: &SampleInput,
    expected_output: &mut Option<String>,
) -> Result<(f64, u64), String> {
    check_exit(path, index, engine, sample)?;
    if sample.stdout.is_empty() {
        return Err(format!(
            "{path} round {index} is missing {engine} output for equality checking"
        ));
    }
    let output = semantic_output(&sample.stdout);
    if expected_output
        .as_ref()
        .is_some_and(|expected| expected != &output)
    {
        return Err(format!("{path} round {index} has differing engine outputs"));
    }
    expected_output.get_or_insert(output);
    let score = sample
        .score
        .filter(|score| score.is_finite() && *score > 0.0)
        .ok_or_else(|| format!("{path} round {index} has an invalid {engine} score"))?;
    if crate::jetstream::score(Path::new(path), &sample.stdout) != Some(score) {
        return Err(format!(
            "{path} round {index} has a score/output mismatch for {engine}"
        ));
    }
    Ok((score, peak_rss(path, index, engine, sample)?))
}

fn diagnostic_comparisons(
    path: &str,
    samples: &BTreeMap<String, EngineSamples>,
    config: DiagnosticAbConfig,
) -> BTreeMap<String, DiagnosticPairAnalysis> {
    [
        (config.on_engine, config.off_engine),
        (config.on_engine, "bun"),
        (config.on_engine, "node"),
    ]
    .into_iter()
    .map(|(candidate, reference)| {
        let pair = diagnostic_pair(path, samples, candidate, reference);
        (format!("{candidate}_vs_{reference}"), pair)
    })
    .collect()
}

fn diagnostic_pair(
    path: &str,
    samples: &BTreeMap<String, EngineSamples>,
    candidate: &str,
    reference: &str,
) -> DiagnosticPairAnalysis {
    let candidate_samples = samples.get(candidate).expect("known candidate");
    let reference_samples = samples.get(reference).expect("known reference");
    DiagnosticPairAnalysis {
        candidate_engine: candidate.into(),
        reference_engine: reference.into(),
        score: analyze_diagnostic_metric(
            path,
            candidate,
            reference,
            "score",
            &candidate_samples.scores,
            &reference_samples.scores,
        ),
        max_rss: analyze_diagnostic_metric(
            path,
            candidate,
            reference,
            "max_rss",
            &candidate_samples.rss_bytes,
            &reference_samples.rss_bytes,
        ),
    }
}

fn analyze_diagnostic_metric(
    path: &str,
    candidate_name: &str,
    reference_name: &str,
    metric: &str,
    candidate: &[f64],
    reference: &[f64],
) -> DiagnosticMetricAnalysis {
    let candidate_median = median(candidate);
    let reference_median = median(reference);
    let pair_name = format!("{candidate_name}_vs_{reference_name}");
    let seed = derive_seed(path, &pair_name, metric);
    let paired_ratio_interval_95 =
        paired_bootstrap_log_ratio_interval(candidate, reference, BOOTSTRAP_REPLICATES, seed);
    DiagnosticMetricAnalysis {
        candidate_median,
        reference_median,
        median_ratio: median_log_ratio(candidate, reference).exp(),
        interval_excludes_tie: paired_ratio_interval_95[0] > 1.0
            || paired_ratio_interval_95[1] < 1.0,
        paired_ratio_interval_95,
        seed: format!("0x{seed:016x}"),
    }
}
