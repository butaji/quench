use super::input::{FixtureInput, SampleInput};
use super::report::{EngineMedians, FixtureAnalysis, MetricAnalysis, PairAnalysis, RoundEvidence};
use super::rounds::{
    EngineSamples, check_exit, collect_rounds, engine_medians, fixture_sha256, peak_rss,
};
use super::stats::{derive_seed, median_log_ratio, paired_bootstrap_log_ratio_interval};
use crate::stats::median;
use super::{BOOTSTRAP_REPLICATES, MINIMUM_SCORE_RATIO, QUENCH, maximum_rss_ratio};
use crate::jetstream::SubScores;
use crate::sub_scores::{PeerKind, classify};
use std::collections::BTreeMap;

pub(super) fn analyze_fixture(
    path: &str,
    fixture: &FixtureInput,
    requested_rounds: usize,
    engines: &[&str],
    suite: crate::Suite,
) -> Result<FixtureAnalysis, String> {
    if !fixture.valid || !fixture.output_equal {
        return Err(format!("{path} is invalid or its engine outputs differ"));
    }
    let input_sha256 = fixture_sha256(path, fixture)?;
    if fixture.rounds.len() != requested_rounds {
        return Err(format!(
            "{path} contains {} rounds; report requested {requested_rounds}",
            fixture.rounds.len()
        ));
    }
    let (raw_rounds, samples) =
        collect_rounds(path, &fixture.rounds, engines, |index, engine, sample| {
            standard_sample(path, index, engine, sample)
        })?;
    let medians = engine_medians(&samples);
    let comparisons = standard_comparisons(path, &samples, engines, suite);
    let qualified = comparisons.values().all(|comparison| comparison.qualified);
    let kind = board_kind(&raw_rounds, &medians, requested_rounds);
    Ok(FixtureAnalysis {
        input_sha256,
        paired_rounds: requested_rounds,
        raw_rounds,
        engine_medians: medians,
        comparisons,
        qualified,
        kind,
    })
}

fn standard_sample(
    path: &str,
    index: usize,
    engine: &str,
    sample: &SampleInput,
) -> Result<(f64, u64), String> {
    check_exit(path, index, engine, sample)?;
    let score = sample
        .score
        .filter(|score| score.is_finite())
        .ok_or_else(|| format!("{path} round {index} has an invalid {engine} score"))?;
    Ok((score, peak_rss(path, index, engine, sample)?))
}

fn standard_comparisons(
    path: &str,
    samples: &BTreeMap<String, EngineSamples>,
    engines: &[&str],
    suite: crate::Suite,
) -> BTreeMap<String, PairAnalysis> {
    let quench = samples.get(QUENCH).expect("quench samples");
    let mut comparisons = BTreeMap::new();
    for comparator in engines.iter().filter(|engine| **engine != QUENCH) {
        let reference = samples.get(*comparator).expect("comparator samples");
        let score = analyze_metric(path, comparator, "score", &quench.scores, &reference.scores);
        let max_rss = analyze_metric(
            path,
            comparator,
            "max_rss",
            &quench.rss_bytes,
            &reference.rss_bytes,
        );
        let qualified = score_ratio_qualifies(
            score.median_ratio,
            score.paired_ratio_interval_95[0],
            MINIMUM_SCORE_RATIO,
        ) && rss_ratio_qualifies(
            max_rss.median_ratio,
            max_rss.paired_ratio_interval_95[1],
            maximum_rss_ratio(suite),
        );
        comparisons.insert(
            (*comparator).to_string(),
            PairAnalysis {
                score,
                max_rss,
                qualified,
            },
        );
    }
    comparisons
}

pub(super) fn rss_ratio_qualifies(median_ratio: f64, upper_bound: f64, maximum_ratio: f64) -> bool {
    median_ratio <= maximum_ratio && upper_bound < maximum_ratio
}

pub(super) fn score_ratio_qualifies(
    median_ratio: f64,
    lower_bound: f64,
    minimum_ratio: f64,
) -> bool {
    median_ratio >= minimum_ratio && lower_bound > minimum_ratio
}

fn analyze_metric(
    path: &str,
    comparator: &str,
    metric: &str,
    quench: &[f64],
    reference: &[f64],
) -> MetricAnalysis {
    let quench_median = median(quench);
    let comparator_median = median(reference);
    let seed = derive_seed(path, comparator, metric);
    let median_ratio = median_log_ratio(quench, reference).exp();
    let paired_ratio_interval_95 =
        paired_bootstrap_log_ratio_interval(quench, reference, BOOTSTRAP_REPLICATES, seed);
    MetricAnalysis {
        quench_median,
        comparator_median,
        median_ratio,
        interval_excludes_tie: paired_ratio_interval_95[0] > 1.0
            || paired_ratio_interval_95[1] < 1.0,
        paired_ratio_interval_95,
        seed: format!("0x{seed:016x}"),
    }
}

/// Quench's median sub-scores against the best peer's, the peer with the highest median score.
fn board_kind(
    rounds: &[RoundEvidence],
    medians: &BTreeMap<String, EngineMedians>,
    requested_rounds: usize,
) -> Option<PeerKind> {
    let quench = median_sub_scores(&engine_sub_scores(rounds, QUENCH), requested_rounds)?;
    let (peer, _) = medians
        .iter()
        .filter(|(name, _)| name.as_str() != QUENCH)
        .max_by(|left, right| left.1.score.total_cmp(&right.1.score))?;
    let peer_scores = median_sub_scores(&engine_sub_scores(rounds, peer), requested_rounds)?;
    Some(PeerKind {
        peer: peer.clone(),
        kind: classify(quench, peer_scores),
    })
}

fn engine_sub_scores(rounds: &[RoundEvidence], engine: &str) -> Vec<SubScores> {
    rounds
        .iter()
        .filter_map(|round| round.samples.get(engine)?.sub_scores)
        .collect()
}

/// The field-wise median of one engine's sub-scores, when every round recorded them.
fn median_sub_scores(sub_scores: &[SubScores], requested_rounds: usize) -> Option<SubScores> {
    if sub_scores.len() != requested_rounds {
        return None;
    }
    let median_of =
        |select: fn(&SubScores) -> f64| median(&sub_scores.iter().map(select).collect::<Vec<_>>());
    Some(SubScores {
        first: median_of(|scores| scores.first),
        worst: median_of(|scores| scores.worst),
        average: median_of(|scores| scores.average),
    })
}
