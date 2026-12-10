use crate::*;

pub(crate) fn summary(rounds: &[RoundRecord], engine: &str) -> EngineSummary {
    let samples = rounds
        .iter()
        .filter_map(|round| round.samples.get(engine))
        .collect::<Vec<_>>();
    let scores = samples
        .iter()
        .filter_map(|sample| sample.score)
        .filter(|score| score.is_finite())
        .collect();
    let rss = samples
        .iter()
        .filter_map(|sample| sample.peak_rss_bytes)
        .collect();
    EngineSummary {
        median_score: median_f64(scores),
        median_max_rss_bytes: median_u64(rss),
        valid_samples: samples.into_iter().filter(|sample| sample.valid()).count(),
    }
}

/// The element at `len / UPPER_MEDIAN_DIVISOR` of a sorted sample is its upper median.
const UPPER_MEDIAN_DIVISOR: usize = 2;

pub(crate) fn median_f64(mut values: Vec<f64>) -> Option<f64> {
    values.sort_by(f64::total_cmp);
    values.get(values.len() / UPPER_MEDIAN_DIVISOR).copied()
}

pub(crate) fn median_u64(mut values: Vec<u64>) -> Option<u64> {
    values.sort_unstable();
    values.get(values.len() / UPPER_MEDIAN_DIVISOR).copied()
}

pub(crate) fn median_u128(mut values: Vec<u128>) -> Option<u128> {
    values.sort_unstable();
    values.get(values.len() / UPPER_MEDIAN_DIVISOR).copied()
}

pub(crate) fn now_ns() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos())
}
