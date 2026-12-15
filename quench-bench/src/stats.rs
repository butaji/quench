use crate::*;
use std::cmp::Ordering;

pub(crate) fn summary(rounds: &[RoundRecord], engine: &str) -> EngineSummary {
    let samples = rounds
        .iter()
        .filter_map(|round| round.samples.get(engine))
        .collect::<Vec<_>>();
    let scores: Vec<f64> = samples
        .iter()
        .filter_map(|sample| sample.score)
        .filter(|score| score.is_finite())
        .collect();
    let rss: Vec<u64> = samples
        .iter()
        .filter_map(|sample| sample.peak_rss_bytes)
        .collect();
    EngineSummary {
        median_score: upper_median(scores, f64::total_cmp),
        median_max_rss_bytes: upper_median(rss, u64::cmp),
        valid_samples: samples.into_iter().filter(|sample| sample.valid()).count(),
    }
}

/// The upper median of a sample: the element at len / 2 of its sorted values, None when it is empty.
pub(crate) fn upper_median<T: Copy>(mut values: Vec<T>, compare: impl FnMut(&T, &T) -> Ordering) -> Option<T> {
    values.sort_by(compare);
    values.get(values.len() / MIDDLE_PAIR).copied()
}

/// The median of a sample: its middle element, or the mean of the two middle elements when it has an even length.
pub(crate) fn median(values: &[f64]) -> f64 {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let middle = sorted.len() / MIDDLE_PAIR;
    if sorted.len().is_multiple_of(MIDDLE_PAIR) {
        (sorted[middle - 1] + sorted[middle]) / MIDDLE_PAIR as f64
    } else {
        sorted[middle]
    }
}

/// Elements that an even-length median averages.
const MIDDLE_PAIR: usize = 2;

pub(crate) fn now_ns() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos())
}
