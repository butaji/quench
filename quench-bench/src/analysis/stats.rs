use super::{BOOTSTRAP_BASE_SEED, BOOTSTRAP_INTERVAL_LEVEL};

pub(super) fn is_hex(value: &str) -> bool {
    value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

pub(super) fn is_sha256(value: &str) -> bool {
    value.len() == 64 && is_hex(value)
}

pub(super) fn is_source_revision(value: &str) -> bool {
    value.len() == 40 && is_hex(value)
}

pub(super) fn median(values: &[f64]) -> f64 {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let middle = sorted.len() / 2;
    if sorted.len().is_multiple_of(2) {
        (sorted[middle - 1] + sorted[middle]) / 2.0
    } else {
        sorted[middle]
    }
}

pub(super) fn median_log_ratio(quench: &[f64], reference: &[f64]) -> f64 {
    median(
        &quench
            .iter()
            .zip(reference)
            .map(|(quench, reference)| (quench / reference).ln())
            .collect::<Vec<_>>(),
    )
}

pub(super) fn paired_bootstrap_log_ratio_interval(
    quench: &[f64],
    reference: &[f64],
    replicates: usize,
    seed: u64,
) -> [f64; 2] {
    let mut random = XorShift64::new(seed);
    let mut log_ratios = vec![0.0; quench.len()];
    let mut log_ratios_by_replicate = Vec::with_capacity(replicates);
    for _ in 0..replicates {
        for slot in &mut log_ratios {
            let round = random.index(quench.len());
            *slot = (quench[round] / reference[round]).ln();
        }
        log_ratios_by_replicate.push(median(&log_ratios));
    }
    log_ratios_by_replicate.sort_by(f64::total_cmp);
    let tail = (1.0 - BOOTSTRAP_INTERVAL_LEVEL) / 2.0;
    [
        quantile(&log_ratios_by_replicate, tail).exp(),
        quantile(&log_ratios_by_replicate, 1.0 - tail).exp(),
    ]
}

fn quantile(sorted: &[f64], probability: f64) -> f64 {
    let position = probability * (sorted.len() - 1) as f64;
    let lower = position.floor() as usize;
    let upper = position.ceil() as usize;
    let fraction = position - lower as f64;
    sorted[lower] + (sorted[upper] - sorted[lower]) * fraction
}

pub(super) fn derive_seed(path: &str, comparator: &str, metric: &str) -> u64 {
    let mut hash = BOOTSTRAP_BASE_SEED ^ 0xcbf2_9ce4_8422_2325;
    for byte in path
        .bytes()
        .chain([0])
        .chain(comparator.bytes())
        .chain([0])
        .chain(metric.bytes())
    {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

struct XorShift64 {
    state: u64,
}

impl XorShift64 {
    fn new(seed: u64) -> Self {
        Self {
            state: if seed == 0 { BOOTSTRAP_BASE_SEED } else { seed },
        }
    }

    fn next(&mut self) -> u64 {
        let mut value = self.state;
        value ^= value >> 12;
        value ^= value << 25;
        value ^= value >> 27;
        self.state = value;
        value.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    fn index(&mut self, length: usize) -> usize {
        (self.next() % length as u64) as usize
    }
}
