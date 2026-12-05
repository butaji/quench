//! Median and seeded bootstrap intervals over paired percentage deltas.

use super::*;

pub(super) fn median(values: &[f64]) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    let mut ordered = values.to_vec();
    ordered.sort_by(f64::total_cmp);
    let middle = ordered.len() / 2;
    Some(if ordered.len().is_multiple_of(2) {
        (ordered[middle - 1] + ordered[middle]) / 2.0
    } else {
        ordered[middle]
    })
}

pub(super) fn bootstrap_interval(values: &[f64]) -> Option<[f64; 2]> {
    if values.is_empty() {
        return None;
    }
    let lower_quantile = (100.0 - BOOTSTRAP_INTERVAL_PERCENT) / 200.0;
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
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    *state
}
