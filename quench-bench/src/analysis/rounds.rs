use super::input::{FixtureInput, RoundInput, SampleInput};
use super::report::{EngineMedians, RawSample, RoundEvidence};
use super::stats::is_sha256;
use crate::stats::median;
use std::collections::BTreeMap;

/// One engine's measured scores and peak RSS, in round order.
pub(super) struct EngineSamples {
    pub(super) scores: Vec<f64>,
    pub(super) rss_bytes: Vec<f64>,
}

pub(super) fn fixture_sha256(path: &str, fixture: &FixtureInput) -> Result<String, String> {
    fixture
        .source
        .sha256
        .clone()
        .filter(|hash| is_sha256(hash))
        .ok_or_else(|| format!("{path} has no valid fixture SHA-256"))
}

fn engine_samples(engines: &[&str], capacity: usize) -> BTreeMap<String, EngineSamples> {
    engines
        .iter()
        .map(|engine| {
            (
                (*engine).to_string(),
                EngineSamples {
                    scores: Vec::with_capacity(capacity),
                    rss_bytes: Vec::with_capacity(capacity),
                },
            )
        })
        .collect()
}

/// Checks a round's identity, its rotating execution order and that every engine is present.
fn check_round_shape(
    path: &str,
    round: &RoundInput,
    index: usize,
    engines: &[&str],
) -> Result<(), String> {
    if round.round != index {
        return Err(format!("{path} has noncontiguous round identities"));
    }
    let expected_order = engines
        .iter()
        .cycle()
        .skip(index % engines.len())
        .take(engines.len())
        .map(|engine| (*engine).to_string())
        .collect::<Vec<_>>();
    if round.execution_order != expected_order {
        return Err(format!(
            "{path} round {index} did not use the recorded rotating order"
        ));
    }
    if round.samples.len() != engines.len() {
        return Err(format!("{path} round {index} is missing an engine sample"));
    }
    Ok(())
}

pub(super) fn check_exit(
    path: &str,
    index: usize,
    engine: &str,
    sample: &SampleInput,
) -> Result<(), String> {
    if sample.status != 0 || sample.timed_out {
        return Err(format!("{path} round {index} has an invalid {engine} exit"));
    }
    Ok(())
}

pub(super) fn peak_rss(
    path: &str,
    index: usize,
    engine: &str,
    sample: &SampleInput,
) -> Result<u64, String> {
    sample
        .peak_rss_bytes
        .filter(|rss| *rss > 0)
        .ok_or_else(|| format!("{path} round {index} has invalid {engine} RSS"))
}

/// Records every round's samples: `measure` validates one sample and returns its score and
/// peak RSS, and the per-round evidence keeps the raw sample beside them.
pub(super) fn collect_rounds(
    path: &str,
    rounds: &[RoundInput],
    engines: &[&str],
    mut measure: impl FnMut(usize, &str, &SampleInput) -> Result<(f64, u64), String>,
) -> Result<(Vec<RoundEvidence>, BTreeMap<String, EngineSamples>), String> {
    let mut samples = engine_samples(engines, rounds.len());
    let mut raw_rounds = Vec::with_capacity(rounds.len());
    for (index, round) in rounds.iter().enumerate() {
        check_round_shape(path, round, index, engines)?;
        let mut raw_samples = BTreeMap::new();
        for engine in engines {
            let sample = round
                .samples
                .get(*engine)
                .ok_or_else(|| format!("{path} round {index} is missing the {engine} sample"))?;
            let (score, rss) = measure(index, engine, sample)?;
            let engine_samples = samples.get_mut(*engine).expect("all engines initialized");
            engine_samples.scores.push(score);
            engine_samples.rss_bytes.push(rss as f64);
            raw_samples.insert(
                (*engine).to_string(),
                RawSample::of(path, sample, score, rss),
            );
        }
        raw_rounds.push(RoundEvidence {
            round: round.round,
            execution_order: round.execution_order.clone(),
            samples: raw_samples,
        });
    }
    Ok((raw_rounds, samples))
}

pub(super) fn engine_medians(
    samples: &BTreeMap<String, EngineSamples>,
) -> BTreeMap<String, EngineMedians> {
    samples
        .iter()
        .map(|(name, sample)| {
            (
                name.clone(),
                EngineMedians {
                    score: median(&sample.scores),
                    max_rss_bytes: median(&sample.rss_bytes),
                },
            )
        })
        .collect()
}
