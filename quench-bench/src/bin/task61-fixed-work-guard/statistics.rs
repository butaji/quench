//! Median and seeded bootstrap intervals over paired percentage deltas.

use super::*;

/// The whole of a percentage: a ratio of 1.0 is this many percent.
pub(super) const PERCENT_TOTAL: f64 = 100.0;
/// The tails of a two-sided interval, which share the excluded percentage between them.
const TWO_SIDED_TAILS: f64 = 2.0;
/// The middle samples of an even-length set: their mean is the set's median.
const MEDIAN_PAIR: usize = 2;
/// The left shift of the first xorshift64 step.
const XORSHIFT_LEFT_FIRST: u32 = 13;
/// The right shift of the xorshift64 step.
const XORSHIFT_RIGHT: u32 = 7;
/// The final left shift of the xorshift64 step.
const XORSHIFT_LEFT_LAST: u32 = 17;

pub(super) fn median(values: &[f64]) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    let mut ordered = values.to_vec();
    ordered.sort_by(f64::total_cmp);
    let middle = ordered.len() / MEDIAN_PAIR;
    Some(if ordered.len().is_multiple_of(MEDIAN_PAIR) {
        (ordered[middle - 1] + ordered[middle]) / MEDIAN_PAIR as f64
    } else {
        ordered[middle]
    })
}

pub(super) fn bootstrap_interval(values: &[f64]) -> Option<[f64; 2]> {
    if values.is_empty() {
        return None;
    }
    let lower_quantile =
        (PERCENT_TOTAL - BOOTSTRAP_INTERVAL_PERCENT) / (PERCENT_TOTAL * TWO_SIDED_TAILS);
    let upper_quantile = 1.0 - lower_quantile;
    let lower = (lower_quantile * (BOOTSTRAP_REPLICATES - 1) as f64).round() as usize;
    let upper = (upper_quantile * (BOOTSTRAP_REPLICATES - 1) as f64).round() as usize;
    let mut random = BOOTSTRAP_SEED ^ values.len() as u64;
    let mut samples = Vec::with_capacity(BOOTSTRAP_REPLICATES);
    let mut draw = Vec::with_capacity(values.len());
    for _ in 0..BOOTSTRAP_REPLICATES {
        draw.clear();
        for _ in 0..values.len() {
            draw.push(values[next_random(&mut random) as usize % values.len()]);
        }
        samples.push(median(&draw).unwrap());
    }
    samples.sort_by(f64::total_cmp);
    Some([samples[lower], samples[upper]])
}

pub(super) fn next_random(state: &mut u64) -> u64 {
    *state ^= *state << XORSHIFT_LEFT_FIRST;
    *state ^= *state >> XORSHIFT_RIGHT;
    *state ^= *state << XORSHIFT_LEFT_LAST;
    *state
}
