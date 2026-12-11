use super::input::{ArtifactInput, EngineInput, FixtureInput, SuiteInput};
use super::jit::validate_engine;
use super::stats::{is_sha256, is_source_revision};
use super::{DiagnosticAbConfig, MIN_QUALIFYING_ROUNDS, diagnostic_ab_engines};
use crate::JitMode;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const SUPPORTED_SCHEMAS: [u32; 8] = [5, 6, 7, 9, 10, 11, 12, 14];

pub(super) fn validate_suite(input: &SuiteInput) -> Result<(), String> {
    check_schema(input)?;
    check_suite_flags(input)?;
    check_suite_qualification(input)?;
    check_suite_corpus(input)?;
    check_suite_engines(input)?;
    check_suite_fixtures(input)?;
    check_suite_inputs(input)
}

pub(super) fn validate_diagnostic_ab(
    input: &SuiteInput,
    config: DiagnosticAbConfig,
) -> Result<(), String> {
    check_schema(input)?;
    check_diagnostic_flags(input, config)?;
    check_diagnostic_status(input, config)?;
    check_diagnostic_provenance(input, config)?;
    check_diagnostic_arms(input, config)?;
    validate_engine(named_engine(input, "bun"), input.suite, input.jit_mode)?;
    validate_engine(named_engine(input, "node"), input.suite, input.jit_mode)?;
    check_diagnostic_fixture(input, config)
}

fn check_schema(input: &SuiteInput) -> Result<(), String> {
    if !SUPPORTED_SCHEMAS.contains(&input.schema) && input.schema != crate::SUITE_REPORT_SCHEMA {
        return Err(format!(
            "unsupported benchmark report schema {}",
            input.schema
        ));
    }
    Ok(())
}

fn check_suite_flags(input: &SuiteInput) -> Result<(), String> {
    if input.jit_diagnostics {
        return Err("JIT-diagnostic reports cannot be used for qualification analysis".into());
    }
    if input.jit_wasm_root_only {
        return Err("root-only JIT reports cannot be used for qualification analysis".into());
    }
    if input.jit_wasm_root_first {
        return Err("root-first JIT reports cannot be used for qualification analysis".into());
    }
    if input.jit_wasm_root.is_some() || input.jit_wasm_selective {
        return Err(
            "experimental Wasm tiering reports cannot be used for qualification analysis".into(),
        );
    }
    if input.jit_wasm_selective_ab {
        return Err(
            "Wasm JIT A/B diagnostic reports cannot be used for qualification analysis".into(),
        );
    }
    Ok(())
}

fn check_suite_qualification(input: &SuiteInput) -> Result<(), String> {
    if !input.qualification_ready || !input.complete {
        return Err("benchmark report is incomplete or not qualification_ready".to_string());
    }
    if input.rounds_requested < MIN_QUALIFYING_ROUNDS {
        return Err(format!(
            "benchmark report has {} rounds; at least {MIN_QUALIFYING_ROUNDS} are required",
            input.rounds_requested
        ));
    }
    if input.source_dirty {
        return Err("benchmark source tree was dirty".to_string());
    }
    Ok(())
}

fn check_suite_corpus(input: &SuiteInput) -> Result<(), String> {
    if provenance_missing(input) {
        return Err("benchmark report is missing timeout or host/toolchain provenance".to_string());
    }
    if !input.corpus.checkout_clean
        || input.corpus.pinned_revision != input.corpus.checkout_revision
    {
        return Err("benchmark corpus is dirty or unpinned".to_string());
    }
    Ok(())
}

fn check_suite_engines(input: &SuiteInput) -> Result<(), String> {
    let engines = input
        .engines
        .iter()
        .map(|engine| engine.name.as_str())
        .collect::<BTreeSet<_>>();
    let required = input.suite.engine_names();
    let expected = required.iter().copied().collect::<BTreeSet<_>>();
    if engines != expected || input.engines.len() != required.len() {
        return Err(format!(
            "benchmark report does not contain exactly the required engines: {}",
            required.join(", ")
        ));
    }
    for engine in &input.engines {
        validate_engine(engine, input.suite, input.jit_mode)?;
    }
    Ok(())
}

fn check_suite_fixtures(input: &SuiteInput) -> Result<(), String> {
    if input.fixtures.is_empty()
        || input
            .fixtures
            .iter()
            .any(|(path, fixture)| fixture.source.path != *path)
        || !crate::fixture_selection_is_valid(
            input.suite,
            &input.fixtures.keys().map(PathBuf::from).collect::<Vec<_>>(),
        )
    {
        return Err("benchmark report contains an invalid fixture selection".to_string());
    }
    let complete_fixture_set = input.fixtures.len() == input.suite.fixture_names().len();
    if input.corpus.fixture_set_matches != complete_fixture_set {
        return Err(
            "benchmark corpus fixture-set proof does not match the selected fixtures".into(),
        );
    }
    Ok(())
}

fn check_suite_inputs(input: &SuiteInput) -> Result<(), String> {
    if !suite_inputs_complete(&input.suite_inputs) {
        return Err(
            "benchmark report has incomplete or duplicate suite input provenance".to_string(),
        );
    }
    if !is_source_revision(&input.source_revision) {
        return Err("benchmark report has an invalid source revision".to_string());
    }
    Ok(())
}

fn check_diagnostic_flags(input: &SuiteInput, config: DiagnosticAbConfig) -> Result<(), String> {
    if input.suite != crate::Suite::JetStream3 || input.jit_mode != JitMode::Jit {
        return Err(format!(
            "{} requires JetStream3 default JIT mode",
            config.report_kind
        ));
    }
    if !input.jit_wasm_selective_ab
        || input.jit_diagnostics
        || input.jit_wasm_root.is_some()
        || input.jit_wasm_root_only
        || input.jit_wasm_root_first
        || input.jit_wasm_selective
    {
        return Err(format!(
            "{} report contains conflicting diagnostic modes",
            config.report_kind
        ));
    }
    Ok(())
}

fn check_diagnostic_status(input: &SuiteInput, config: DiagnosticAbConfig) -> Result<(), String> {
    if !input.complete || input.qualification_ready {
        return Err(format!(
            "{} requires a complete diagnostic report with qualification_ready=false",
            config.report_kind
        ));
    }
    if input.rounds_requested < config.minimum_rounds {
        return Err(format!(
            "{} has {} rounds; at least {} are required",
            config.report_kind, input.rounds_requested, config.minimum_rounds,
        ));
    }
    Ok(())
}

fn check_diagnostic_provenance(
    input: &SuiteInput,
    config: DiagnosticAbConfig,
) -> Result<(), String> {
    if provenance_missing(input) {
        return Err(format!(
            "{} report is missing timeout or host/toolchain provenance",
            config.report_kind
        ));
    }
    let corpus = &input.corpus;
    if !corpus.checkout_clean
        || corpus.pinned_revision != corpus.checkout_revision
        || corpus.fixture_set_matches
    {
        return Err(format!(
            "{} corpus is dirty, unpinned, or has a mismatched fixture-set claim",
            config.report_kind
        ));
    }
    if !is_source_revision(&input.source_revision) {
        return Err(format!(
            "{} report has an invalid source revision",
            config.report_kind
        ));
    }
    if !suite_inputs_complete(&input.suite_inputs) {
        return Err(format!(
            "{} report has incomplete suite input provenance",
            config.report_kind
        ));
    }
    Ok(())
}

fn check_diagnostic_arms(input: &SuiteInput, config: DiagnosticAbConfig) -> Result<(), String> {
    check_engine_set(input, config)?;
    let off = named_engine(input, config.off_engine);
    let on = named_engine(input, config.on_engine);
    check_quench_arm(off)?;
    check_quench_arm(on)?;
    check_arms_match(off, on, config)?;
    check_experiment_switch(off, on, config)?;
    check_arm_environments(off, on, config)
}

fn check_engine_set(input: &SuiteInput, config: DiagnosticAbConfig) -> Result<(), String> {
    let engine_names = input
        .engines
        .iter()
        .map(|engine| engine.name.as_str())
        .collect::<BTreeSet<_>>();
    let expected_engines = diagnostic_ab_engines(config);
    if engine_names.len() != expected_engines.len()
        || input.engines.len() != expected_engines.len()
        || expected_engines
            .iter()
            .any(|name| !engine_names.contains(*name))
    {
        return Err(format!(
            "{} report must contain exactly the two Quench arms, Bun, and Node",
            config.report_kind
        ));
    }
    Ok(())
}

fn check_quench_arm(quench: &EngineInput) -> Result<(), String> {
    if quench_identity_invalid(quench) || quench_proof_invalid(quench) {
        return Err(format!(
            "{} has invalid default-JIT provenance",
            quench.name
        ));
    }
    Ok(())
}

fn quench_identity_invalid(quench: &EngineInput) -> bool {
    quench.executable.is_empty()
        || quench.version.trim().is_empty()
        || !is_sha256(&quench.executable_sha256)
        || quench.jit_proof_command.is_empty()
        || quench.inherits_environment
        || quench.jit_mode != "enabled-by-default"
        || !quench.argv.is_empty()
}

fn quench_proof_invalid(quench: &EngineInput) -> bool {
    quench.jit_proof_command.len() != 1
        || quench.jit_proof_command[0] != quench.executable
        || !quench.jit_proof.contains("default JIT")
}

fn check_arms_match(
    off: &EngineInput,
    on: &EngineInput,
    config: DiagnosticAbConfig,
) -> Result<(), String> {
    if off.executable != on.executable
        || off.executable_sha256 != on.executable_sha256
        || off.version != on.version
        || off.argv != on.argv
        || off.jit_mode != on.jit_mode
        || off.jit_proof_command != on.jit_proof_command
    {
        return Err(format!(
            "{} Quench arms must use the same executable and default-JIT arguments",
            config.report_kind
        ));
    }
    Ok(())
}

fn check_experiment_switch(
    off: &EngineInput,
    on: &EngineInput,
    config: DiagnosticAbConfig,
) -> Result<(), String> {
    if off
        .environment
        .get(config.switch_env)
        .is_none_or(|value| value != config.off_value)
        || on
            .environment
            .get(config.switch_env)
            .is_none_or(|value| value != config.on_value)
    {
        return Err(format!(
            "{} must explicitly set its experiment switch off and on",
            config.report_kind
        ));
    }
    Ok(())
}

fn check_arm_environments(
    off: &EngineInput,
    on: &EngineInput,
    config: DiagnosticAbConfig,
) -> Result<(), String> {
    let mut off_environment = off.environment.clone();
    let mut on_environment = on.environment.clone();
    off_environment.remove(config.switch_env);
    on_environment.remove(config.switch_env);
    if off_environment != on_environment {
        return Err(format!(
            "{} Quench environments differ beyond the experiment switch",
            config.report_kind
        ));
    }
    Ok(())
}

fn check_diagnostic_fixture(input: &SuiteInput, config: DiagnosticAbConfig) -> Result<(), String> {
    if input.fixtures.len() != 1 {
        return Err(format!(
            "{} report must contain only {}",
            config.report_kind, config.fixture_name
        ));
    }
    let (fixture_path, fixture) = input.fixtures.iter().next().expect("one fixture");
    check_diagnostic_fixture_identity(fixture_path, fixture, config)?;
    if !fixture.valid || !fixture.output_equal || !fixture.unsupported_engines.is_empty() {
        return Err(format!(
            "{} requires valid, output-equal samples from all four engines",
            config.report_kind
        ));
    }
    if fixture.rounds.len() != input.rounds_requested {
        return Err(format!(
            "{} contains {} rounds; report requested {}",
            config.fixture_name,
            fixture.rounds.len(),
            input.rounds_requested
        ));
    }
    Ok(())
}

fn check_diagnostic_fixture_identity(
    fixture_path: &str,
    fixture: &FixtureInput,
    config: DiagnosticAbConfig,
) -> Result<(), String> {
    let expected_fixture_path = crate::Suite::JetStream3
        .fixture(config.fixture_name)
        .display()
        .to_string();
    let fixture_name = Path::new(fixture_path)
        .file_name()
        .and_then(|name| name.to_str());
    if fixture_path != expected_fixture_path
        || fixture_name != Some(config.fixture_name)
        || fixture.source.path != fixture_path
    {
        return Err(format!(
            "{} report is pinned to the {} fixture",
            config.report_kind, config.fixture_name
        ));
    }
    Ok(())
}

fn named_engine<'a>(input: &'a SuiteInput, name: &str) -> &'a EngineInput {
    input
        .engines
        .iter()
        .find(|engine| engine.name == name)
        .expect("validated diagnostic engine set")
}

/// Whether the run's host, toolchain, timeout and process-metrics provenance is present.
fn provenance_missing(input: &SuiteInput) -> bool {
    input.timeout_ms == 0
        || input.host.uname.trim().is_empty()
        || input.host.rustc.trim().is_empty()
        || input.host.process_metrics_backend.trim().is_empty()
}

fn suite_inputs_complete(inputs: &[ArtifactInput]) -> bool {
    let paths = inputs
        .iter()
        .map(|artifact| artifact.path.as_str())
        .collect::<BTreeSet<_>>();
    paths.len() == inputs.len()
        && !inputs.is_empty()
        && inputs.iter().all(|artifact| {
            !artifact.path.is_empty() && artifact.sha256.as_deref().is_some_and(is_sha256)
        })
}
