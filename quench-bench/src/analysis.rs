mod diagnostic;
mod fixture;
mod input;
mod jit;
mod report;
mod rounds;
mod stats;
mod validate;

use input::{ArtifactInput, EngineInput, SuiteInput};
use report::{AnalysisReport, BootstrapMethod, FixtureAnalysis};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::{NON_RELEASE_WARNING, now_ns, sha256};
use diagnostic::run_diagnostic_ab_analysis;
use fixture::analyze_fixture;
use validate::{validate_diagnostic_ab, validate_suite};

pub(crate) const MIN_QUALIFYING_ROUNDS: usize = 11;
const MIN_DIAGNOSTIC_SCREEN_ROUNDS: usize = 3;
/// A `--flag VALUE` option spans two arguments.
const ARGUMENTS_PER_VALUED_OPTION: usize = 2;
const BOOTSTRAP_REPLICATES: usize = 100_000;
const BOOTSTRAP_INTERVAL_LEVEL: f64 = 0.95;
const BOOTSTRAP_BASE_SEED: u64 = 0x51A7_BEEF_CAFE_2C31;
const MINIMUM_SCORE_RATIO: f64 = 1.20;
const V8_V7_MAXIMUM_RSS_RATIO: f64 = 0.80;
const QUENCH: &str = "quench";
/// Schema version of the analysis report this module writes.
const ANALYSIS_REPORT_SCHEMA: u32 = 4;

#[derive(Clone, Copy)]
pub(crate) struct DiagnosticAbConfig {
    pub(crate) report_kind: &'static str,
    pub(crate) off_engine: &'static str,
    pub(crate) on_engine: &'static str,
    pub(crate) switch_env: &'static str,
    pub(crate) off_value: &'static str,
    pub(crate) on_value: &'static str,
    pub(crate) fixture_name: &'static str,
    pub(crate) minimum_rounds: usize,
}

pub(crate) static SELECTIVE_HANDOFF_CONFIG: DiagnosticAbConfig = DiagnosticAbConfig {
    report_kind: "jit_wasm_selective_handoff_ab_diagnostic",
    off_engine: "quench_selective_handoff_off",
    on_engine: "quench_selective_handoff_on",
    switch_env: "QUENCH_DEV",
    off_value: "",
    on_value: "wasm-selective",
    fixture_name: "gcc-loops-wasm",
    minimum_rounds: MIN_DIAGNOSTIC_SCREEN_ROUNDS,
};

fn diagnostic_ab_engines(config: DiagnosticAbConfig) -> [&'static str; 4] {
    [config.off_engine, config.on_engine, "bun", "node"]
}

pub(crate) fn run(args: &[String]) -> Result<(), String> {
    let (input_path, output_path) = parse_args(args)?;
    let input = read_input(&input_path)?;
    warn_if_non_release(&input);
    if input.jit_wasm_selective_ab {
        let config = SELECTIVE_HANDOFF_CONFIG;
        validate_diagnostic_ab(&input, config)?;
        return run_diagnostic_ab_analysis(&input, &input_path, output_path.as_deref(), config);
    }
    validate_suite(&input)?;
    let report = suite_report(input, &input_path)?;
    let bytes = serde_json::to_vec_pretty(&report)
        .map_err(|error| format!("cannot encode analysis report: {error}"))?;
    emit(&bytes, output_path.as_deref())?;
    if !report.qualified {
        eprintln!("qualification: failed; see per-fixture comparisons");
        std::process::exit(1);
    }
    let comparison_count = report
        .fixtures
        .values()
        .map(|fixture| fixture.comparisons.len())
        .sum::<usize>();
    eprintln!(
        "qualification: passed all {} selected fixtures and {comparison_count} fixture-engine comparisons for {:?}",
        report.fixtures.len(),
        report.suite
    );
    Ok(())
}

fn read_input(path: &Path) -> Result<SuiteInput, String> {
    let bytes =
        fs::read(path).map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    serde_json::from_slice(&bytes).map_err(|error| format!("invalid benchmark report: {error}"))
}

fn suite_report(input: SuiteInput, input_path: &Path) -> Result<AnalysisReport, String> {
    let (input_report_sha256, quench_bench_binary) = analyzed_input(input_path)?;
    let engines = input.suite.engine_names();
    let fixtures = suite_fixtures(&input, engines)?;
    let qualified = fixtures.values().all(|fixture| fixture.qualified);
    let corpus_revision = corpus_revision(&input)?;
    let engine_provenance = engine_provenance(&input, engines);
    let analysis_runtime = format!("quench-bench Rust analyzer; {}", input.host.rustc);
    Ok(AnalysisReport {
        schema: ANALYSIS_REPORT_SCHEMA,
        created_unix_ns: now_ns(),
        input_report_path: input_path.display().to_string(),
        input_report_sha256,
        suite: input.suite,
        jit_mode: input.jit_mode,
        quench_bench_binary,
        source_revision: input.source_revision,
        source_dirty: input.source_dirty,
        corpus_revision,
        timeout_ms: input.timeout_ms,
        host: input.host,
        engine_provenance,
        rounds_per_fixture: input.rounds_requested,
        analysis_runtime,
        quench_release_build: input.quench_release_build,
        minimum_score_ratio: MINIMUM_SCORE_RATIO,
        maximum_rss_ratio: maximum_rss_ratio(input.suite),
        suite_inputs: input.suite_inputs,
        bootstrap: BootstrapMethod::new(
            "resample round indices jointly for Quench and comparator",
            "exp(median(log(Quench / comparator)))",
        ),
        fixtures,
        qualified,
    })
}

fn suite_fixtures(
    input: &SuiteInput,
    engines: &[&str],
) -> Result<BTreeMap<String, FixtureAnalysis>, String> {
    let mut fixtures = BTreeMap::new();
    for (fixture_path, fixture) in &input.fixtures {
        let name = Path::new(fixture_path)
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| format!("invalid fixture path: {fixture_path}"))?;
        let measured = engines
            .iter()
            .copied()
            .filter(|engine| !fixture.unsupported_engines.contains_key(*engine))
            .collect::<Vec<_>>();
        fixtures.insert(
            name.to_string(),
            analyze_fixture(
                fixture_path,
                fixture,
                input.rounds_requested,
                &measured,
                input.suite,
            )?,
        );
    }
    Ok(fixtures)
}

/// The provenance of each named engine, in the order given.
fn engine_provenance(input: &SuiteInput, names: &[&str]) -> Vec<EngineInput> {
    names
        .iter()
        .map(|name| {
            input
                .engines
                .iter()
                .find(|engine| engine.name == *name)
                .expect("validated engine provenance")
                .clone()
        })
        .collect()
}

fn corpus_revision(input: &SuiteInput) -> Result<String, String> {
    input
        .corpus
        .pinned_revision
        .clone()
        .ok_or_else(|| "benchmark corpus has no pinned revision".to_string())
}

/// The analysed report's hash and the analyzer binary's identity.
fn analyzed_input(input_path: &Path) -> Result<(String, ArtifactInput), String> {
    let input_report_sha256 = sha256(input_path)
        .ok_or_else(|| format!("cannot hash {} with shasum", input_path.display()))?;
    let binary_path = std::env::current_exe()
        .map_err(|error| format!("cannot resolve analyzer executable: {error}"))?;
    Ok((input_report_sha256, artifact_input(&binary_path)?))
}

fn emit(bytes: &[u8], output_path: Option<&Path>) -> Result<(), String> {
    let Some(path) = output_path else {
        println!("{}", std::str::from_utf8(bytes).expect("JSON is UTF-8"));
        return Ok(());
    };
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| format!("cannot create {}: {error}", path.display()))?;
    use std::io::Write;
    file.write_all(bytes)
        .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
    println!("wrote {}", path.display());
    Ok(())
}

fn warn_if_non_release(input: &SuiteInput) {
    if !input.quench_release_build {
        eprintln!("{NON_RELEASE_WARNING}");
    }
}

fn parse_args(args: &[String]) -> Result<(PathBuf, Option<PathBuf>), String> {
    let input = args
        .first()
        .map(PathBuf::from)
        .ok_or_else(|| "usage: quench-bench --analyze REPORT [--out JSON]".to_string())?;
    let mut output = None;
    let mut index = 1;
    while index < args.len() {
        match args[index].as_str() {
            "--out" if index + 1 < args.len() => {
                output = Some(PathBuf::from(&args[index + 1]));
                index += ARGUMENTS_PER_VALUED_OPTION;
            }
            "--out" => return Err("--out requires a path".to_string()),
            other => return Err(format!("unknown analysis option: {other}")),
        }
    }
    Ok((input, output))
}

fn artifact_input(path: &Path) -> Result<ArtifactInput, String> {
    let metadata =
        fs::metadata(path).map_err(|error| format!("cannot stat {}: {error}", path.display()))?;
    let modified_unix_ns = metadata
        .modified()
        .ok()
        .and_then(|modified| modified.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|duration| duration.as_nanos());
    let hash = sha256(path).ok_or_else(|| format!("cannot hash {}", path.display()))?;
    Ok(ArtifactInput {
        path: path.display().to_string(),
        size_bytes: Some(metadata.len()),
        modified_unix_ns,
        sha256: Some(hash),
    })
}

fn maximum_rss_ratio(suite: crate::Suite) -> f64 {
    match suite {
        crate::Suite::JetStream3 => 1.0,
        crate::Suite::V8V7 => V8_V7_MAXIMUM_RSS_RATIO,
    }
}

#[cfg(test)]
mod tests;
