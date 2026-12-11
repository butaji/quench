use super::super::input::{
    ArtifactInput, CorpusInput, EngineInput, FixtureInput, HostInput, RoundInput, SampleInput,
    SuiteInput,
};
use super::super::{DiagnosticAbConfig, SELECTIVE_HANDOFF_CONFIG};
use std::collections::BTreeMap;

pub(super) fn engine(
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

pub(super) fn diagnostic_ab_input() -> SuiteInput {
    diagnostic_ab_input_for(&SELECTIVE_HANDOFF_CONFIG)
}

/// The JetStream score and peak RSS a diagnostic A/B engine reports in the synthetic report.
pub(super) fn diagnostic_ab_score(config: &DiagnosticAbConfig, name: &str) -> (f64, u64) {
    if name == config.off_engine {
        (100.0, 100)
    } else if name == config.on_engine {
        (110.0, 90)
    } else {
        match name {
            "bun" => (100.0, 120),
            "node" => (90.0, 110),
            _ => unreachable!(),
        }
    }
}

/// The synthetic round `round` of a diagnostic A/B report: execution order and each engine's sample.
pub(super) fn diagnostic_ab_round(
    config: &DiagnosticAbConfig,
    engines: &[&str],
    round: usize,
) -> RoundInput {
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
            let (score, rss) = diagnostic_ab_score(config, name);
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
    RoundInput {
        round,
        execution_order,
        samples,
    }
}

pub(super) fn diagnostic_ab_test_engines(config: &DiagnosticAbConfig) -> Vec<EngineInput> {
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
    vec![direct_off, direct_on, bun, node]
}

pub(super) fn diagnostic_ab_test_fixture(
    config: &DiagnosticAbConfig,
    fixture_path: &str,
) -> FixtureInput {
    let engines = super::super::diagnostic_ab_engines(*config);
    let mut rounds = Vec::new();
    for round in 0..config.minimum_rounds {
        rounds.push(diagnostic_ab_round(config, &engines, round));
    }
    FixtureInput {
        source: ArtifactInput {
            path: fixture_path.into(),
            size_bytes: Some(1),
            modified_unix_ns: None,
            sha256: Some("e".repeat(64)),
        },
        valid: true,
        output_equal: true,
        unsupported_engines: BTreeMap::new(),
        rounds,
    }
}

pub(super) fn diagnostic_ab_test_host() -> HostInput {
    HostInput {
        uname: "Linux".into(),
        rustc: "rustc test".into(),
        model: None,
        memory_bytes: None,
        memory_limit_bytes: None,
        cpu_quota: None,
        process_metrics_backend: "test".into(),
    }
}

pub(super) fn diagnostic_ab_test_corpus() -> CorpusInput {
    CorpusInput {
        pinned_revision: Some("b".repeat(40)),
        checkout_revision: Some("b".repeat(40)),
        checkout_clean: true,
        fixture_set_matches: false,
    }
}

pub(super) fn diagnostic_ab_input_for(config: &DiagnosticAbConfig) -> SuiteInput {
    let fixture_path = format!("quench-bench/jetstream/{}", config.fixture_name);
    let fixture = diagnostic_ab_test_fixture(config, &fixture_path);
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
        host: diagnostic_ab_test_host(),
        corpus: diagnostic_ab_test_corpus(),
        engines: diagnostic_ab_test_engines(config),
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
