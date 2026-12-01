use super::{
    ArtifactInput, CorpusInput, DiagnosticAbConfig, EngineInput, FixtureInput, HostInput,
    RoundInput, SELECTIVE_HANDOFF_CONFIG, SampleInput, SuiteInput,
    analyze_diagnostic_ab_fixture, median, median_log_ratio,
    maximum_rss_ratio, paired_bootstrap_log_ratio_interval, rss_ratio_qualifies,
    score_ratio_qualifies, MINIMUM_SCORE_RATIO,
    validate_diagnostic_ab, validate_engine, validate_suite,
};
use crate::{JitMode, Suite};
use std::collections::BTreeMap;

#[test]
fn score_qualification_requires_the_twenty_percent_margin() {
    let target = MINIMUM_SCORE_RATIO;
    assert_eq!(target, 1.20);
    assert!(!score_ratio_qualifies(1.19, 1.18, target));
    assert!(!score_ratio_qualifies(1.20, 1.20, target));
    assert!(score_ratio_qualifies(1.21, 1.2001, target));
    assert!(!score_ratio_qualifies(1.01, 1.0001, target));
}

#[test]
fn v8_v7_rss_qualification_requires_twenty_percent_less_memory() {
    let target = maximum_rss_ratio(Suite::V8V7);
    assert_eq!(target, 0.80);
    assert!(!rss_ratio_qualifies(0.99, 0.999, target));
    assert!(!rss_ratio_qualifies(1.0 / 1.2, 0.84, target));
    assert!(!rss_ratio_qualifies(0.79, 0.80, target));
    assert!(!rss_ratio_qualifies(0.81, 0.79, target));
    assert!(rss_ratio_qualifies(0.79, 0.7999, target));
    assert_eq!(maximum_rss_ratio(Suite::JetStream3), 1.0);
}

fn engine(
    name: &str,
    jit_mode: &str,
    argv: &[&str],
    environment: &[(&str, &str)],
    jit_proof: &str,
) -> EngineInput {
    EngineInput {
        name: name.into(),
        executable: format!("/{name}"),
        executable_sha256: "a".repeat(64),
        version: "test".into(),
        argv: argv.iter().map(|value| (*value).into()).collect(),
        environment: environment
            .iter()
            .map(|(key, value)| ((*key).into(), (*value).into()))
            .collect::<BTreeMap<_, _>>(),
        inherits_environment: false,
        jit_mode: jit_mode.into(),
        jit_proof_command: vec!["probe".into()],
        jit_proof: jit_proof.into(),
    }
}

fn diagnostic_ab_input() -> SuiteInput {
    diagnostic_ab_input_for(&SELECTIVE_HANDOFF_CONFIG)
}

fn diagnostic_ab_input_for(config: &DiagnosticAbConfig) -> SuiteInput {
    let off_environment = [(config.switch_env, config.off_value)];
    let on_environment = [(config.switch_env, config.on_value)];
    let mut direct_off = engine(
        config.off_engine,
        "enabled-by-default",
        &[],
        &off_environment,
        "process launched with the default JIT and explicit A/B switch",
    );
    direct_off.executable = "/quench".into();
    direct_off.executable_sha256 = "d".repeat(64);
    direct_off.version = "Quench JIT test".into();
    direct_off.jit_proof_command = vec!["/quench".into()];
    let mut direct_on = direct_off.clone();
    direct_on.name = config.on_engine.into();
    direct_on.environment = on_environment
        .iter()
        .map(|(key, value)| ((*key).into(), (*value).into()))
        .collect();
    direct_on.jit_proof = "process launched with the default JIT and explicit A/B switch".into();
    let bun = engine(
        "bun",
        "enabled-and-probed",
        &[],
        &[("BUN_JSC_useJIT", "1")],
        "reported useJIT=true",
    );
    let node = engine(
        "node",
        "enabled-and-probed",
        &[],
        &[],
        "completed compiling hot function",
    );
    let fixture_path = format!("quench-bench/jetstream/{}", config.fixture_name);
    let engines = super::diagnostic_ab_engines(*config);
    let mut rounds = Vec::new();
    for round in 0..config.minimum_rounds {
        let execution_order = engines
            .iter()
            .cycle()
            .skip(round % engines.len())
            .take(engines.len())
            .map(|name| (*name).to_string())
            .collect::<Vec<_>>();
        let samples = engines
            .iter()
            .map(|name| {
                let (score, rss) = if *name == config.off_engine {
                    (100.0, 100)
                } else if *name == config.on_engine {
                    (110.0, 90)
                } else {
                    match *name {
                        "bun" => (100.0, 120),
                        "node" => (90.0, 110),
                        _ => unreachable!(),
                    }
                };
                (
                    (*name).into(),
                    SampleInput {
                        status: 0,
                        timed_out: false,
                        wall_ns: 1_000,
                        peak_rss_bytes: Some(rss),
                        score: Some(score),
                        stdout: format!(
                            "Running {}\n{} Score {score} pts\n",
                            config.fixture_name, config.fixture_name
                        ),
                    },
                )
            })
            .collect();
        rounds.push(RoundInput {
            round,
            execution_order,
            samples,
        });
    }
    let fixture = FixtureInput {
        source: ArtifactInput {
            path: fixture_path.clone(),
            size_bytes: Some(1),
            modified_unix_ns: None,
            sha256: Some("e".repeat(64)),
        },
        valid: true,
        output_equal: true,
        unsupported_engines: BTreeMap::new(),
        rounds,
    };
    SuiteInput {
        schema: crate::SUITE_REPORT_SCHEMA,
        quench_release_build: true,
        suite: crate::Suite::JetStream3,
        jit_mode: crate::JitMode::Jit,
        jit_diagnostics: false,
        jit_wasm_root: None,
        jit_wasm_root_only: false,
        jit_wasm_root_first: false,
        jit_wasm_selective: false,
        jit_wasm_selective_ab: true,
        rounds_requested: config.minimum_rounds,
        timeout_ms: 1_000,
        source_revision: "a".repeat(40),
        source_dirty: false,
        host: HostInput {
            uname: "Linux".into(),
            rustc: "rustc test".into(),
            model: None,
            memory_bytes: None,
            memory_limit_bytes: None,
            cpu_quota: None,
            process_metrics_backend: "test".into(),
        },
        corpus: CorpusInput {
            pinned_revision: Some("b".repeat(40)),
            checkout_revision: Some("b".repeat(40)),
            checkout_clean: true,
            fixture_set_matches: false,
        },
        engines: vec![direct_off, direct_on, bun, node],
        suite_inputs: vec![ArtifactInput {
            path: "quench-bench/jetstream/cli.js".into(),
            size_bytes: Some(1),
            modified_unix_ns: None,
            sha256: Some("c".repeat(64)),
        }],
        fixtures: BTreeMap::from([(fixture_path, fixture)]),
        complete: true,
        qualification_ready: false,
    }
}

#[test]
fn median_handles_odd_and_even_samples() {
    assert_eq!(median(&[9.0, 1.0, 5.0]), 5.0);
    assert_eq!(median(&[9.0, 1.0, 5.0, 3.0]), 4.0);
}

#[test]
fn paired_bootstrap_preserves_a_constant_ratio() {
    let reference = (0..11).map(f64::from).collect::<Vec<_>>();
    let quench = reference
        .iter()
        .map(|value| value * 1.75)
        .collect::<Vec<_>>();
    let interval = paired_bootstrap_log_ratio_interval(&quench, &reference, 2_000, 0xabc);
    assert!((interval[0] - 1.75).abs() < 1e-12);
    assert!((interval[1] - 1.75).abs() < 1e-12);
}

#[test]
fn paired_log_ratio_uses_matched_rounds_not_a_ratio_of_medians() {
    let quench = [2.0, 20.0, 30.0];
    let reference = [1.0, 2.0, 10.0];
    assert!((median_log_ratio(&quench, &reference).exp() - 3.0).abs() < 1e-12);
    assert_ne!(median(&quench) / median(&reference), 3.0);
}

#[test]
fn analyzer_rejects_root_only_reports_even_if_they_claim_qualification() {
    let input = SuiteInput {
        schema: crate::SUITE_REPORT_SCHEMA,
        quench_release_build: true,
        suite: Suite::JetStream3,
        jit_mode: JitMode::Jit,
        jit_diagnostics: false,
        jit_wasm_root: None,
        jit_wasm_root_only: true,
        jit_wasm_root_first: false,
        jit_wasm_selective: false,
        jit_wasm_selective_ab: false,
        rounds_requested: 11,
        timeout_ms: 1_000,
        source_revision: "test".into(),
        source_dirty: false,
        host: HostInput {
            uname: "Linux".into(),
            rustc: "rustc test".into(),
            model: None,
            memory_bytes: None,
            memory_limit_bytes: None,
            cpu_quota: None,
            process_metrics_backend: "test".into(),
        },
        corpus: CorpusInput {
            pinned_revision: None,
            checkout_revision: None,
            checkout_clean: true,
            fixture_set_matches: true,
        },
        engines: Vec::new(),
        suite_inputs: Vec::new(),
        fixtures: BTreeMap::new(),
        complete: true,
        qualification_ready: true,
    };

    assert_eq!(
        validate_suite(&input).unwrap_err(),
        "root-only JIT reports cannot be used for qualification analysis"
    );
}

#[test]
fn analyzer_rejects_root_first_reports_even_if_they_claim_qualification() {
    let input = SuiteInput {
        schema: crate::SUITE_REPORT_SCHEMA,
        quench_release_build: true,
        suite: Suite::JetStream3,
        jit_mode: JitMode::Jit,
        jit_diagnostics: false,
        jit_wasm_root: None,
        jit_wasm_root_only: false,
        jit_wasm_root_first: true,
        jit_wasm_selective: false,
        jit_wasm_selective_ab: false,
        rounds_requested: 11,
        timeout_ms: 1_000,
        source_revision: "test".into(),
        source_dirty: false,
        host: HostInput {
            uname: "Linux".into(),
            rustc: "rustc test".into(),
            model: None,
            memory_bytes: None,
            memory_limit_bytes: None,
            cpu_quota: None,
            process_metrics_backend: "test".into(),
        },
        corpus: CorpusInput {
            pinned_revision: None,
            checkout_revision: None,
            checkout_clean: true,
            fixture_set_matches: true,
        },
        engines: Vec::new(),
        suite_inputs: Vec::new(),
        fixtures: BTreeMap::new(),
        complete: true,
        qualification_ready: true,
    };

    assert_eq!(
        validate_suite(&input).unwrap_err(),
        "root-first JIT reports cannot be used for qualification analysis"
    );
}

#[test]
fn analyzer_rejects_diagnostic_ab_reports_even_if_they_claim_qualification() {
    let input = SuiteInput {
        schema: crate::SUITE_REPORT_SCHEMA,
        quench_release_build: true,
        suite: Suite::JetStream3,
        jit_mode: JitMode::Jit,
        jit_diagnostics: false,
        jit_wasm_root: None,
        jit_wasm_root_only: false,
        jit_wasm_root_first: false,
        jit_wasm_selective: false,
        jit_wasm_selective_ab: true,
        rounds_requested: 11,
        timeout_ms: 1_000,
        source_revision: "test".into(),
        source_dirty: false,
        host: HostInput {
            uname: "Linux".into(),
            rustc: "rustc test".into(),
            model: None,
            memory_bytes: None,
            memory_limit_bytes: None,
            cpu_quota: None,
            process_metrics_backend: "test".into(),
        },
        corpus: CorpusInput {
            pinned_revision: None,
            checkout_revision: None,
            checkout_clean: true,
            fixture_set_matches: true,
        },
        engines: Vec::new(),
        suite_inputs: Vec::new(),
        fixtures: BTreeMap::new(),
        complete: true,
        qualification_ready: true,
    };

    assert_eq!(
        validate_suite(&input).unwrap_err(),
        "Wasm JIT A/B diagnostic reports cannot be used for qualification analysis"
    );
}

#[test]
fn diagnostic_ab_analysis_validates_provenance_and_reports_paired_nonqualifying_ratios() {
    let input = diagnostic_ab_input();
    validate_diagnostic_ab(&input, SELECTIVE_HANDOFF_CONFIG)
        .expect("four-engine GCC-Wasm diagnostic provenance");
    let fixture = input
        .fixtures
        .values()
        .next()
        .expect("one GCC-Wasm fixture");
    let analysis = analyze_diagnostic_ab_fixture(
        "quench-bench/jetstream/gcc-loops-wasm",
        fixture,
        SELECTIVE_HANDOFF_CONFIG.minimum_rounds,
        SELECTIVE_HANDOFF_CONFIG,
    )
    .expect("paired diagnostic analysis");

    assert!(!analysis.qualified);
    assert_eq!(analysis.paired_rounds, SELECTIVE_HANDOFF_CONFIG.minimum_rounds);
    assert_eq!(analysis.comparisons.len(), 3);
    let on_vs_off = analysis
        .comparisons
        .get("quench_selective_handoff_on_vs_quench_selective_handoff_off")
        .expect("direct path on/off comparison");
    assert_eq!(on_vs_off.candidate_engine, SELECTIVE_HANDOFF_CONFIG.on_engine);
    assert_eq!(on_vs_off.reference_engine, SELECTIVE_HANDOFF_CONFIG.off_engine);
    assert!((on_vs_off.score.median_ratio - 1.1).abs() < 1e-12);
    assert!((on_vs_off.max_rss.median_ratio - 0.9).abs() < 1e-12);
    assert!(
        analysis
            .comparisons
            .contains_key("quench_selective_handoff_on_vs_bun")
    );
    assert!(
        analysis
            .comparisons
            .contains_key("quench_selective_handoff_on_vs_node")
    );

    let mut invalid_provenance = diagnostic_ab_input();
    invalid_provenance
        .engines
        .iter_mut()
        .find(|engine| engine.name == SELECTIVE_HANDOFF_CONFIG.on_engine)
        .unwrap()
        .environment
        .insert(SELECTIVE_HANDOFF_CONFIG.switch_env.into(), SELECTIVE_HANDOFF_CONFIG.off_value.into());
    assert!(validate_diagnostic_ab(&invalid_provenance, SELECTIVE_HANDOFF_CONFIG).is_err());

    let mut mismatched_output = diagnostic_ab_input();
    mismatched_output
        .fixtures
        .values_mut()
        .next()
        .unwrap()
        .rounds[0]
        .samples
        .get_mut("bun")
        .unwrap()
        .stdout = "different semantic output\n".into();
    assert!(
        analyze_diagnostic_ab_fixture(
            "quench-bench/jetstream/gcc-loops-wasm",
            mismatched_output.fixtures.values().next().unwrap(),
            SELECTIVE_HANDOFF_CONFIG.minimum_rounds,
            SELECTIVE_HANDOFF_CONFIG,
        )
        .is_err()
    );
}

#[test]
fn selective_handoff_ab_accepts_gcc_screen_and_is_never_qualifying() {
    let input = diagnostic_ab_input_for(&SELECTIVE_HANDOFF_CONFIG);
    validate_diagnostic_ab(&input, SELECTIVE_HANDOFF_CONFIG)
        .expect("three-round GCC-Wasm selective-handoff provenance");
    assert!(validate_suite(&input).is_err());
    let fixture = input
        .fixtures
        .values()
        .next()
        .expect("one GCC-Wasm fixture");
    let analysis = analyze_diagnostic_ab_fixture(
        "quench-bench/jetstream/gcc-loops-wasm",
        fixture,
        3,
        SELECTIVE_HANDOFF_CONFIG,
    )
    .expect("paired selective-handoff diagnostic analysis");

    assert!(!analysis.qualified);
    assert_eq!(analysis.paired_rounds, 3);
    assert!(
        analysis
            .comparisons
            .contains_key("quench_selective_handoff_on_vs_quench_selective_handoff_off")
    );
    assert!(
        analysis
            .comparisons
            .contains_key("quench_selective_handoff_on_vs_bun")
    );
    assert!(
        analysis
            .comparisons
            .contains_key("quench_selective_handoff_on_vs_node")
    );

    let selected = SELECTIVE_HANDOFF_CONFIG;
    assert_eq!(
        selected.report_kind,
        "jit_wasm_selective_handoff_ab_diagnostic"
    );
    assert_eq!(selected.minimum_rounds, 3);
    assert_eq!(selected.off_engine, SELECTIVE_HANDOFF_CONFIG.off_engine);
    assert_eq!(selected.on_engine, SELECTIVE_HANDOFF_CONFIG.on_engine);
    assert_eq!(SELECTIVE_HANDOFF_CONFIG.switch_env, "QUENCH_DEV");

    let mut invalid_switch = diagnostic_ab_input_for(&SELECTIVE_HANDOFF_CONFIG);
    invalid_switch
        .engines
        .iter_mut()
        .find(|engine| engine.name == SELECTIVE_HANDOFF_CONFIG.on_engine)
        .unwrap()
        .environment
        .insert(SELECTIVE_HANDOFF_CONFIG.switch_env.into(), SELECTIVE_HANDOFF_CONFIG.off_value.into());
    assert!(validate_diagnostic_ab(&invalid_switch, SELECTIVE_HANDOFF_CONFIG).is_err());
}

#[test]
fn jetstream_jit_engines_require_enabled_mode_proofs() {
    let engines = [
        engine(
            "quench",
            "enabled-by-default",
            &[],
            &[],
            "process launched with the default JIT",
        ),
        engine(
            "bun",
            "enabled-and-probed",
            &[],
            &[("BUN_JSC_useJIT", "1")],
            "reported useJIT=true",
        ),
        engine(
            "node",
            "enabled-and-probed",
            &[],
            &[],
            "completed compiling hot function",
        ),
    ];
    for engine in &engines {
        validate_engine(engine, Suite::JetStream3, JitMode::Jit).unwrap();
    }

    let no_jit = engine("node", "disabled-and-probed", &["--jitless"], &[], "true");
    assert!(validate_engine(&no_jit, Suite::JetStream3, JitMode::Jit).is_err());
}
