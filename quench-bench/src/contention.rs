use super::{
    EngineSpec, FixedWorkPlan, FixedWorkRound, FixedWorkRoundAttempt, FixedWorkSampleKind,
    HostRecord, Sample,
};
use serde::Serialize;
use std::collections::BTreeMap;

pub(super) const MAX_RETRIES: usize = 2;

const RATE_REFERENCE_PERCENTILE: usize = 75;
const MIN_RATE_REFERENCE_SAMPLES: usize = 5;
const MIN_IPC_REFERENCE_RATIO: f64 = 0.90;
const MIN_CYCLE_RATE_REFERENCE_RATIO: f64 = 0.90;
const INVOLUNTARY_SWITCH_REFERENCE_PERCENTILE: usize = 25;
const MIN_INVOLUNTARY_SWITCH_REFERENCE_SAMPLES: usize = 5;
const MAX_INVOLUNTARY_SWITCH_RATE_RATIO: f64 = 4.0;
const NANOSECONDS_PER_SECOND: f64 = std::time::Duration::from_secs(1).as_nanos() as f64;
const MAX_LOAD_PER_LOGICAL_CPU: f64 = 1.0;
/// Percentiles are parts of this many: `percentile_value / PERCENTILE_DENOMINATOR`.
const PERCENTILE_DENOMINATOR: usize = 100;

#[derive(Clone, Serialize)]
pub(super) struct Policy {
    rate_reference_percentile: usize,
    min_rate_reference_samples: usize,
    min_ipc_reference_ratio: f64,
    min_cycle_rate_reference_ratio: f64,
    involuntary_switch_reference_percentile: usize,
    min_involuntary_switch_reference_samples: usize,
    max_involuntary_switch_rate_ratio: f64,
    max_load_per_logical_cpu: f64,
    max_retries: usize,
}

pub(super) const POLICY: Policy = Policy {
    rate_reference_percentile: RATE_REFERENCE_PERCENTILE,
    min_rate_reference_samples: MIN_RATE_REFERENCE_SAMPLES,
    min_ipc_reference_ratio: MIN_IPC_REFERENCE_RATIO,
    min_cycle_rate_reference_ratio: MIN_CYCLE_RATE_REFERENCE_RATIO,
    involuntary_switch_reference_percentile: INVOLUNTARY_SWITCH_REFERENCE_PERCENTILE,
    min_involuntary_switch_reference_samples: MIN_INVOLUNTARY_SWITCH_REFERENCE_SAMPLES,
    max_involuntary_switch_rate_ratio: MAX_INVOLUNTARY_SWITCH_RATE_RATIO,
    max_load_per_logical_cpu: MAX_LOAD_PER_LOGICAL_CPU,
    max_retries: MAX_RETRIES,
};

#[cfg(test)]
pub(super) fn verified_clean_assessment() -> Assessment {
    Assessment {
        clean: true,
        checks_complete: true,
        ipc_checked: true,
        involuntary_switch_rate_checked: true,
        load_checked: true,
        ipc: Some(1.0),
        reference_ipc: Some(1.0),
        ipc_reference_samples: Some(MIN_RATE_REFERENCE_SAMPLES),
        effective_cycle_rate_hz: Some(4_000_000_000.0),
        reference_effective_cycle_rate_hz: Some(4_000_000_000.0),
        cycle_rate_reference_samples: Some(MIN_RATE_REFERENCE_SAMPLES),
        involuntary_switches_per_second: Some(1.0),
        reference_involuntary_switches_per_second: Some(1.0),
        involuntary_switch_reference_samples: Some(MIN_INVOLUNTARY_SWITCH_REFERENCE_SAMPLES),
        load_per_logical_cpu: Some(0.0),
        reasons: Vec::new(),
    }
}

#[derive(Clone, serde::Deserialize, Serialize)]
pub(super) struct Assessment {
    clean: bool,
    checks_complete: bool,
    ipc_checked: bool,
    involuntary_switch_rate_checked: bool,
    load_checked: bool,
    ipc: Option<f64>,
    reference_ipc: Option<f64>,
    ipc_reference_samples: Option<usize>,
    effective_cycle_rate_hz: Option<f64>,
    reference_effective_cycle_rate_hz: Option<f64>,
    cycle_rate_reference_samples: Option<usize>,
    involuntary_switches_per_second: Option<f64>,
    reference_involuntary_switches_per_second: Option<f64>,
    involuntary_switch_reference_samples: Option<usize>,
    load_per_logical_cpu: Option<f64>,
    reasons: Vec<Reason>,
}

#[derive(Clone, serde::Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Reason {
    IpcBelowReference { ratio: f64, minimum_ratio: f64 },
    EffectiveCycleRateBelowReference { ratio: f64, minimum_ratio: f64 },
    InvoluntarySwitchRateAboveReference { ratio: f64, maximum_ratio: f64 },
    LoadAtCapacity { load_per_logical_cpu: f64 },
}

#[derive(Default)]
pub(super) struct References {
    ipc: BTreeMap<(String, FixedWorkSampleKind), MetricReference>,
    effective_cycle_rate: BTreeMap<(String, FixedWorkSampleKind), MetricReference>,
    involuntary_switch_rate: BTreeMap<(String, FixedWorkSampleKind), MetricReference>,
}

struct MetricReference {
    value: f64,
    samples: usize,
}

pub(super) fn assess_rounds(
    rounds: &mut [FixedWorkRound],
    engines: &[EngineSpec],
    plan: FixedWorkPlan,
    host: &HostRecord,
) -> References {
    let references = build_references(rounds, engines, plan);
    for round in rounds {
        annotate_maps(
            &mut round.samples,
            &mut round.setup_only_samples,
            engines,
            &references,
            host,
        );
    }
    references
}

pub(super) fn assess_attempt(
    attempt: &mut FixedWorkRoundAttempt,
    engines: &[EngineSpec],
    references: &References,
    host: &HostRecord,
) {
    annotate_maps(
        &mut attempt.samples,
        &mut attempt.setup_only_samples,
        engines,
        references,
        host,
    );
}

pub(super) fn round_is_clean(round: &FixedWorkRound) -> bool {
    maps_are_clean(&round.samples, &round.setup_only_samples)
}

pub(super) fn round_needs_retry(round: &FixedWorkRound) -> bool {
    maps_have_contention(&round.samples, &round.setup_only_samples)
}

pub(super) fn attempt_is_clean(attempt: &FixedWorkRoundAttempt) -> bool {
    maps_are_clean(&attempt.samples, &attempt.setup_only_samples)
}

pub(super) fn sample_is_clean(sample: &Sample) -> bool {
    sample
        .contention
        .as_ref()
        .is_some_and(|assessment| assessment.clean && assessment.checks_complete)
}

fn maps_are_clean(
    samples: &BTreeMap<String, Sample>,
    setup_only_samples: &BTreeMap<String, Sample>,
) -> bool {
    !samples.is_empty()
        && samples.len() == setup_only_samples.len()
        && samples.values().all(sample_is_clean)
        && setup_only_samples.values().all(sample_is_clean)
}

fn maps_have_contention(
    samples: &BTreeMap<String, Sample>,
    setup_only_samples: &BTreeMap<String, Sample>,
) -> bool {
    samples
        .values()
        .chain(setup_only_samples.values())
        .any(sample_has_contention)
}

fn sample_has_contention(sample: &Sample) -> bool {
    sample
        .contention
        .as_ref()
        .is_some_and(|assessment| !assessment.reasons.is_empty())
}

fn annotate_maps(
    samples: &mut BTreeMap<String, Sample>,
    setup_only_samples: &mut BTreeMap<String, Sample>,
    engines: &[EngineSpec],
    references: &References,
    host: &HostRecord,
) {
    for engine in engines {
        let cohort = (engine.executable_sha256.clone(), FixedWorkSampleKind::Work);
        if let Some(sample) = samples.get_mut(engine.name) {
            sample.contention = Some(assess_sample(
                sample,
                references,
                &cohort,
                FixedWorkSampleKind::Work,
                host.logical_cpus,
            ));
        }
        let cohort = (
            engine.executable_sha256.clone(),
            FixedWorkSampleKind::SetupOnly,
        );
        if let Some(sample) = setup_only_samples.get_mut(engine.name) {
            sample.contention = Some(assess_sample(
                sample,
                references,
                &cohort,
                FixedWorkSampleKind::SetupOnly,
                host.logical_cpus,
            ));
        }
    }
}

type CohortValues = BTreeMap<(String, FixedWorkSampleKind), Vec<f64>>;

#[derive(Default)]
struct ReferenceValues {
    ipc: CohortValues,
    cycle_rate: CohortValues,
    switch_rate: CohortValues,
}

fn build_references(
    rounds: &[FixedWorkRound],
    engines: &[EngineSpec],
    plan: FixedWorkPlan,
) -> References {
    let mut values = ReferenceValues::default();
    for round in rounds {
        for engine in engines {
            add_references(
                &mut values,
                engine,
                FixedWorkSampleKind::Work,
                round.samples.get(engine.name),
                plan,
                plan.iterations_per_benchmark,
            );
            add_references(
                &mut values,
                engine,
                FixedWorkSampleKind::SetupOnly,
                round.setup_only_samples.get(engine.name),
                plan,
                0,
            );
        }
    }
    values.into_references()
}

impl ReferenceValues {
    fn into_references(self) -> References {
        References {
            ipc: percentile_references(
                self.ipc,
                MIN_RATE_REFERENCE_SAMPLES,
                RATE_REFERENCE_PERCENTILE,
            ),
            effective_cycle_rate: percentile_references(
                self.cycle_rate,
                MIN_RATE_REFERENCE_SAMPLES,
                RATE_REFERENCE_PERCENTILE,
            ),
            involuntary_switch_rate: percentile_references(
                self.switch_rate,
                MIN_INVOLUNTARY_SWITCH_REFERENCE_SAMPLES,
                INVOLUNTARY_SWITCH_REFERENCE_PERCENTILE,
            ),
        }
    }
}

fn add_references(
    values: &mut ReferenceValues,
    engine: &EngineSpec,
    kind: FixedWorkSampleKind,
    sample: Option<&Sample>,
    plan: FixedWorkPlan,
    iterations: usize,
) {
    let Some(sample) = sample.filter(|sample| sample.valid_fixed_work(plan, iterations)) else {
        return;
    };
    let cohort = (engine.executable_sha256.clone(), kind);
    if let Some(ipc) = sample_ipc(sample) {
        values.ipc.entry(cohort.clone()).or_default().push(ipc);
    }
    let cycle_rate = match kind {
        FixedWorkSampleKind::Work => sample_effective_cycle_rate(sample),
        FixedWorkSampleKind::SetupOnly => None,
    };
    if let Some(cycle_rate) = cycle_rate {
        values
            .cycle_rate
            .entry(cohort.clone())
            .or_default()
            .push(cycle_rate);
    }
    if let Some(rate) = sample_involuntary_switch_rate(sample) {
        values.switch_rate.entry(cohort).or_default().push(rate);
    }
}

fn percentile_references(
    values: CohortValues,
    minimum_samples: usize,
    percentile_value: usize,
) -> BTreeMap<(String, FixedWorkSampleKind), MetricReference> {
    values
        .into_iter()
        .filter_map(|(key, samples)| {
            let count = samples.len();
            (count >= minimum_samples)
                .then(|| {
                    percentile(samples, percentile_value).map(|value| {
                        (
                            key,
                            MetricReference {
                                value,
                                samples: count,
                            },
                        )
                    })
                })
                .flatten()
        })
        .collect()
}

/// A sample's observed value beside its cohort reference.
struct Compared {
    value: Option<f64>,
    reference: Option<f64>,
    reference_samples: Option<usize>,
}

impl Compared {
    fn new(value: Option<f64>, reference: Option<&MetricReference>) -> Self {
        Self {
            value,
            reference: reference.map(|reference| reference.value),
            reference_samples: reference.map(|reference| reference.samples),
        }
    }

    fn checked(&self) -> bool {
        self.value.is_some() && self.reference.is_some()
    }
}

struct Comparisons {
    ipc: Compared,
    cycle_rate: Compared,
    switch_rate: Compared,
}

fn compare_sample(
    sample: &Sample,
    references: &References,
    cohort: &(String, FixedWorkSampleKind),
    kind: FixedWorkSampleKind,
) -> Comparisons {
    let cycle_rate = match kind {
        FixedWorkSampleKind::Work => sample_effective_cycle_rate(sample),
        FixedWorkSampleKind::SetupOnly => None,
    };
    Comparisons {
        ipc: Compared::new(sample_ipc(sample), references.ipc.get(cohort)),
        cycle_rate: Compared::new(cycle_rate, references.effective_cycle_rate.get(cohort)),
        switch_rate: Compared::new(
            sample_involuntary_switch_rate(sample),
            references.involuntary_switch_rate.get(cohort),
        ),
    }
}

fn assess_sample(
    sample: &Sample,
    references: &References,
    cohort: &(String, FixedWorkSampleKind),
    kind: FixedWorkSampleKind,
    logical_cpus: Option<usize>,
) -> Assessment {
    let cmp = compare_sample(sample, references, cohort, kind);
    let load = sample_load(sample)
        .zip(logical_cpus)
        .and_then(|(load, cpus)| (cpus > 0).then_some(load / cpus as f64));
    let reasons = contention_reasons(&cmp, load);
    let cycle_rate_required = matches!(kind, FixedWorkSampleKind::Work);
    let checks_complete = cmp.ipc.checked()
        && (!cycle_rate_required || cmp.cycle_rate.checked())
        && cmp.switch_rate.checked()
        && load.is_some();
    Assessment {
        clean: reasons.is_empty(),
        checks_complete,
        ipc_checked: cmp.ipc.checked(),
        involuntary_switch_rate_checked: cmp.switch_rate.checked(),
        load_checked: load.is_some(),
        ipc: cmp.ipc.value,
        reference_ipc: cmp.ipc.reference,
        ipc_reference_samples: cmp.ipc.reference_samples,
        effective_cycle_rate_hz: cmp.cycle_rate.value,
        reference_effective_cycle_rate_hz: cmp.cycle_rate.reference,
        cycle_rate_reference_samples: cmp.cycle_rate.reference_samples,
        involuntary_switches_per_second: cmp.switch_rate.value,
        reference_involuntary_switches_per_second: cmp.switch_rate.reference,
        involuntary_switch_reference_samples: cmp.switch_rate.reference_samples,
        load_per_logical_cpu: load,
        reasons,
    }
}

fn contention_reasons(cmp: &Comparisons, load: Option<f64>) -> Vec<Reason> {
    [
        ipc_reason(&cmp.ipc),
        cycle_rate_reason(&cmp.cycle_rate),
        switch_rate_reason(&cmp.switch_rate),
        load.filter(|load| *load >= MAX_LOAD_PER_LOGICAL_CPU)
            .map(|load_per_logical_cpu| Reason::LoadAtCapacity {
                load_per_logical_cpu,
            }),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn ipc_reason(compared: &Compared) -> Option<Reason> {
    let ratio = compared.value? / compared.reference?;
    (ratio < MIN_IPC_REFERENCE_RATIO).then_some(Reason::IpcBelowReference {
        ratio,
        minimum_ratio: MIN_IPC_REFERENCE_RATIO,
    })
}

fn cycle_rate_reason(compared: &Compared) -> Option<Reason> {
    let ratio = compared.value? / compared.reference?;
    (ratio < MIN_CYCLE_RATE_REFERENCE_RATIO).then_some(Reason::EffectiveCycleRateBelowReference {
        ratio,
        minimum_ratio: MIN_CYCLE_RATE_REFERENCE_RATIO,
    })
}

fn switch_rate_reason(compared: &Compared) -> Option<Reason> {
    let reference = compared.reference.filter(|reference| *reference > 0.0)?;
    let ratio = compared.value? / reference;
    (ratio > MAX_INVOLUNTARY_SWITCH_RATE_RATIO).then_some(
        Reason::InvoluntarySwitchRateAboveReference {
            ratio,
            maximum_ratio: MAX_INVOLUNTARY_SWITCH_RATE_RATIO,
        },
    )
}

fn sample_ipc(sample: &Sample) -> Option<f64> {
    let instructions = sample.instructions?;
    let cycles = sample.cycles?;
    (cycles > 0).then_some(instructions as f64 / cycles as f64)
}

fn sample_effective_cycle_rate(sample: &Sample) -> Option<f64> {
    let cycles = sample.cycles?;
    (sample.wall_ns > 0).then_some(cycles as f64 * NANOSECONDS_PER_SECOND / sample.wall_ns as f64)
}

fn sample_involuntary_switch_rate(sample: &Sample) -> Option<f64> {
    let switches = sample.involuntary_context_switches?;
    (sample.wall_ns > 0).then_some(switches as f64 * NANOSECONDS_PER_SECOND / sample.wall_ns as f64)
}

fn sample_load(sample: &Sample) -> Option<f64> {
    [sample.host_before.as_ref(), sample.host_after.as_ref()]
        .into_iter()
        .flatten()
        .filter_map(|snapshot| snapshot.load_average.as_ref())
        .map(|load| load.one_minute)
        .reduce(f64::max)
}

fn percentile(mut values: Vec<f64>, percentile_value: usize) -> Option<f64> {
    values.sort_by(f64::total_cmp);
    let index = values.len().checked_sub(1)? * percentile_value / PERCENTILE_DENOMINATOR;
    values.get(index).copied()
}

#[cfg(test)]
mod tests;
