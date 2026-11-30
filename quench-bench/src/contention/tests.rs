use super::{
    MIN_CYCLE_RATE_REFERENCE_RATIO, MIN_IPC_REFERENCE_RATIO, MIN_RATE_REFERENCE_SAMPLES,
    MetricReference, References, assess_sample, percentile,
};
use crate::{FixedWorkSampleKind, HostSnapshot, LoadAverage, Sample};
use std::collections::BTreeMap;

const COHORT: (String, FixedWorkSampleKind) = (String::new(), FixedWorkSampleKind::Work);

#[test]
fn ipc_reference_rejects_the_measured_contention_band() {
    let reference = percentile(vec![5.7, 5.8, 5.9, 6.0, 5.75], 75).unwrap();
    let references = References {
        ipc: BTreeMap::from([(COHORT, metric_reference(reference))]),
        effective_cycle_rate: BTreeMap::from([(
            COHORT,
            metric_reference(4_000_000_000.0),
        )]),
        ..References::default()
    };
    let quiet = sample(5.7, 100, 1_000_000_000, None);
    let loaded = sample(4.8, 2_000, 1_000_000_000, None);
    let quiet_assessment = assess_sample(
        &quiet,
        &references,
        &COHORT,
        FixedWorkSampleKind::Work,
        Some(10),
    );
    let loaded_assessment = assess_sample(
        &loaded,
        &references,
        &COHORT,
        FixedWorkSampleKind::Work,
        Some(10),
    );

    assert!(quiet_assessment.clean);
    assert!(!loaded_assessment.clean);
    assert_eq!(MIN_IPC_REFERENCE_RATIO, 0.90);
}

#[test]
fn switch_rate_reference_rejects_the_measured_contention_band() {
    let quiet_rates = [78.0, 95.0, 156.0, 174.0, 249.0];
    let reference = percentile(quiet_rates.to_vec(), 25).unwrap();
    let references = References {
        effective_cycle_rate: BTreeMap::from([(
            COHORT,
            metric_reference(4_000_000_000.0),
        )]),
        involuntary_switch_rate: BTreeMap::from([(
            COHORT,
            metric_reference(reference),
        )]),
        ..References::default()
    };
    let quiet = sample(5.8, 174, 1_000_000_000, None);
    let loaded = sample(5.8, 761, 1_000_000_000, None);
    let quiet_assessment = assess_sample(
        &quiet,
        &references,
        &COHORT,
        FixedWorkSampleKind::Work,
        Some(10),
    );
    let loaded_assessment = assess_sample(
        &loaded,
        &references,
        &COHORT,
        FixedWorkSampleKind::Work,
        Some(10),
    );

    assert!(quiet_assessment.clean);
    assert!(quiet_assessment.involuntary_switch_rate_checked);
    assert!(!loaded_assessment.clean);
    assert!(matches!(
        loaded_assessment.reasons.as_slice(),
        [super::Reason::InvoluntarySwitchRateAboveReference { .. }]
    ));
}

#[test]
fn saturated_load_is_flagged_even_when_counters_are_typical() {
    let sample = sample(5.8, 100, 1_000_000_000, Some(10.0));
    let references = References {
        ipc: BTreeMap::from([(COHORT, metric_reference(5.8))]),
        effective_cycle_rate: BTreeMap::from([(
            COHORT,
            metric_reference(4_000_000_000.0),
        )]),
        involuntary_switch_rate: BTreeMap::from([(COHORT, metric_reference(100.0))]),
    };
    let assessment = assess_sample(
        &sample,
        &references,
        &COHORT,
        FixedWorkSampleKind::Work,
        Some(10),
    );

    assert!(!assessment.clean);
    assert!(matches!(
        assessment.reasons.as_slice(),
        [super::Reason::LoadAtCapacity { .. }]
    ));
}

#[test]
fn cycle_rate_rejects_a_descheduled_sample_with_normal_ipc() {
    let cycles = 2_085_913_496_u64;
    let instructions = 12_999_847_321_u64;
    let wall_ns = 979_003_875;
    let ipc = instructions as f64 / cycles as f64;
    let references = References {
        ipc: BTreeMap::from([(COHORT, metric_reference(ipc))]),
        effective_cycle_rate: BTreeMap::from([(
            COHORT,
            metric_reference(3_950_000_000.0),
        )]),
        involuntary_switch_rate: BTreeMap::from([(COHORT, metric_reference(105.0))]),
    };
    let mut measured = sample(ipc, 105, wall_ns, Some(9.47));
    measured.instructions = Some(instructions);
    measured.cycles = Some(cycles);
    let assessment = assess_sample(
        &measured,
        &references,
        &COHORT,
        FixedWorkSampleKind::Work,
        Some(10),
    );

    assert!(assessment.ipc_checked);
    assert!(assessment.involuntary_switch_rate_checked);
    assert!(assessment.load_checked);
    assert!(assessment.checks_complete);
    assert!(!assessment.clean);
    assert!(matches!(
        assessment.reasons.as_slice(),
        [super::Reason::EffectiveCycleRateBelowReference { .. }]
    ));
    assert_eq!(MIN_CYCLE_RATE_REFERENCE_RATIO, 0.90);
}

#[test]
fn setup_only_samples_skip_the_work_cycle_rate_check() {
    let setup_cohort = (String::new(), FixedWorkSampleKind::SetupOnly);
    let ipc = 6.2;
    let references = References {
        ipc: BTreeMap::from([(setup_cohort.clone(), metric_reference(ipc))]),
        involuntary_switch_rate: BTreeMap::from([(
            setup_cohort.clone(),
            metric_reference(100.0),
        )]),
        ..References::default()
    };
    let mut setup = sample(ipc, 100, 1_000_000_000, Some(1.0));
    setup.cycles = Some(2_000_000_000);
    setup.instructions = Some(12_400_000_000);
    let assessment = assess_sample(
        &setup,
        &references,
        &setup_cohort,
        FixedWorkSampleKind::SetupOnly,
        Some(10),
    );

    assert!(assessment.clean);
    assert!(assessment.checks_complete);
    assert_eq!(assessment.effective_cycle_rate_hz, None);
    assert_eq!(assessment.reference_effective_cycle_rate_hz, None);
}

fn metric_reference(value: f64) -> MetricReference {
    MetricReference {
        value,
        samples: MIN_RATE_REFERENCE_SAMPLES,
    }
}

fn sample(
    ipc: f64,
    involuntary_context_switches: u64,
    wall_ns: u128,
    one_minute_load: Option<f64>,
) -> Sample {
    let cycles = 4_000_000_000;
    let snapshot = || {
        one_minute_load.map(|one_minute| HostSnapshot {
            captured_unix_ns: 0,
            load_average: Some(LoadAverage {
                one_minute,
                five_minutes: one_minute,
                fifteen_minutes: one_minute,
            }),
            load_average_error: None,
            top_cpu_consumers: Vec::new(),
            process_list_error: None,
        })
    };
    Sample {
        status: 0,
        timed_out: false,
        wall_ns,
        peak_rss_bytes: Some(1),
        score: None,
        instructions: Some((ipc * cycles as f64) as u64),
        cycles: Some(cycles),
        page_faults: None,
        page_reclaims: None,
        involuntary_context_switches: Some(involuntary_context_switches),
        host_before: snapshot(),
        host_after: snapshot(),
        contention: None,
        stdout: String::new(),
        stderr: String::new(),
    }
}
