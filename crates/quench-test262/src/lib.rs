//! Standalone ECMA-262 conformance runner boundary.
//!
//! This crate owns runner outcomes and dispatch.
//!
//! It is the sole owner of test262 metadata, exact harness composition,
//! staging selection, and expected-completion classification. The runtime is
//! treated as an external JavaScript engine and is never given test262 policy.
use std::path::Path;

#[path = "metadata.rs"]
mod metadata;
#[path = "runner.rs"]
mod runner;
pub use metadata::TestMetadata;
pub use runner::Test262Runner;
mod harness_cache;
pub mod ratchet;
pub mod bounded_run;
pub mod reporting;
mod runner_support;
pub use runner_support::{
    WORK_BATCH, cached_harness as harness_sources, negative as classify_test_outcome,
    outcome as execution_outcome, required_timeout_ms, script_source, select_files, test262_root,
    test262_root_or, worker_jobs,
};
pub mod runtime_host;
mod stages;
pub mod waivers;
pub use harness_cache::HarnessCache;
pub use runtime_host::{LinkedCasePrograms, Test262RuntimeHost};
#[cfg(feature = "native-sdk")]
quench_runtime::export_native_js_operations!(Test262RuntimeHost, native_sdk_semantics);
pub use runtime_host::NativeCasePrograms;

/// Whether the linked host omits source compilation and dynamic execution.
pub const NATIVE_SUPPORT_IS_EXECUTION_ONLY: bool =
    quench_runtime::NativeImageSupport::Static.is_available();
/// A hybrid native image requires the shared interpreter and JIT.
pub const NATIVE_SUPPORT_HAS_JIT: bool =
    quench_runtime::NativeImageSupport::DynamicSource.is_available();
pub use stages::{ConformanceStage, ResolvedStage, list_stages, resolve_stages};

use quench_runtime::{DepthCap, ExecutionMode, jit_mode};

/// The switch that runs cases in the interpreter; compiled (JIT) execution is the default.
pub const NO_JIT_FLAG: &str = "--no-jit";
pub const AOT_FLAG: &str = "--aot";
pub const DYNAMIC_SOURCE_FLAG: &str = "--dynamic-source";
pub const NATIVE_COMPILE_REPORT_FILENAME: &str = "compile-report.json";
pub const NATIVE_COMPILE_REPORT_SCHEMA: u32 = 1;
pub const EXPECTED_COMPILER_NEGATIVE: &str = "expected-compiler-negative";

/// Dynamic source support is orthogonal to ahead-of-time object publication.
pub fn take_dynamic_source<T: PartialEq<str>>(args: &mut Vec<T>) -> bool {
    let requested = args.iter().any(|arg| arg == DYNAMIC_SOURCE_FLAG);
    args.retain(|arg| arg != DYNAMIC_SOURCE_FLAG);
    requested
}

/// Select native-only (`--aot`), the interpreter (`--no-jit`), one JIT tier alone (`--b-jit`,
/// `--u-jit`, `--q-jit`) or, by default, every tier, and remove the mode switch. The tier choice is the
/// process's (`jit_mode::set_process`), the one mapping `quench` uses.
pub fn take_execution_mode<T: PartialEq<str>>(args: &mut Vec<T>) -> ExecutionMode {
    let native = args.iter().any(|arg| arg == AOT_FLAG);
    args.retain(|arg| arg != AOT_FLAG);
    let jit = jit_mode::FLAGGED
        .iter()
        .find(|(_, flag)| args.iter().any(|arg| arg == *flag))
        .map_or_else(DepthCap::default, |(mode, _)| *mode);
    args.retain(|arg| !jit_mode::FLAGGED.iter().any(|(_, flag)| arg == *flag));
    jit_mode::set_process(jit);
    if native {
        ExecutionMode::NativeOnly
    } else {
        jit_mode::execution_mode(jit)
    }
}

/// The name reports and logs give `mode`: `no-jit`, the tier alone that runs (`b-jit`, `u-jit`, `q-jit`) or `jit`, or `aot`.
pub fn execution_mode_name(mode: ExecutionMode) -> &'static str {
    match mode {
        ExecutionMode::Interpreted => jit_mode::name(DepthCap::NO_JIT),
        ExecutionMode::Compiled => jit_mode::name(jit_mode::process()),
        ExecutionMode::NativeOnly => "aot",
    }
}

pub fn execution_mode_flag(mode: ExecutionMode) -> Option<&'static str> {
    match mode {
        ExecutionMode::Interpreted => jit_mode::flag_of(DepthCap::NO_JIT),
        ExecutionMode::Compiled => jit_mode::flag_of(jit_mode::process()),
        ExecutionMode::NativeOnly => Some(AOT_FLAG),
    }
}

/// Engine-facing execution contract for an external conformance runner.
pub trait Test262Host: Send {
    /// Configure per-test host policy before dispatch.
    fn configure(&mut self, _metadata: &TestMetadata) {}

    fn native_compilation(&self) -> Option<&NativeCompilation> {
        None
    }

    /// Execute a complete script source.
    fn run_script(&mut self, source: &str) -> Result<(), String>;

    /// Execute a complete ES module source.
    fn run_module_script(&mut self, source: &str) -> Result<(), String>;

    /// Execute harness scripts, then one test script in the same realm.
    fn run_harnessed_script(
        &mut self,
        harness: &[&str],
        source: &str,
        strict: bool,
    ) -> Result<(), String>;

    /// Execute a harnessed script with its source location available to
    /// filesystem-aware hosts (for example, as a dynamic-import referrer).
    fn run_harnessed_script_at(
        &mut self,
        harness: &[&str],
        source: &str,
        strict: bool,
        _path: &Path,
    ) -> Result<(), String> {
        self.run_harnessed_script(harness, source, strict)
    }

    /// Execute harness scripts, then one module in the same realm.
    fn run_harnessed_module(&mut self, harness: &[&str], source: &str) -> Result<(), String>;

    /// Execute a module whose source-file location is known to the runner.
    ///
    /// The default preserves source-only hosts. A filesystem-aware host uses
    /// this location solely to resolve the module's declared specifiers.
    fn run_harnessed_module_at(
        &mut self,
        harness: &[&str],
        source: &str,
        _path: &Path,
    ) -> Result<(), String> {
        self.run_harnessed_module(harness, source)
    }
}

#[derive(Clone, Debug, Default)]
pub struct NativeCompilation {
    pub dynamic_source: bool,
    pub units: Vec<NativeCompiledUnit>,
    pub rejections: u64,
}

#[derive(Clone, Debug)]
pub struct NativeCompiledUnit {
    pub functions: usize,
    pub object_bytes: usize,
    pub object: Option<std::path::PathBuf>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TestVariant {
    Sloppy,
    Strict,
    Module,
    Raw,
}

impl TestVariant {
    pub const ALL: [Self; 4] = [Self::Sloppy, Self::Strict, Self::Module, Self::Raw];
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|variant| variant.name() == name)
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Sloppy => "sloppy",
            Self::Strict => "strict",
            Self::Module => "module",
            Self::Raw => "raw",
        }
    }
}

#[derive(Clone, Debug)]
pub struct VariantOutcome {
    pub variant: TestVariant,
    pub outcome: TestOutcome,
    pub compilation: Option<NativeCompilation>,
}

/// Result of dispatching one test source to the engine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TestOutcome {
    /// The engine completed without an abrupt completion.
    Pass,
    /// The engine rejected or threw while running the test.
    Fail { reason: String },
}

/// Aggregate result for one runner-selected batch or stage.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct StageReport {
    pub total: usize,
    pub passed: usize,
    pub failed: usize,
    /// Raw failures that match their Node waiver; counted in `failed` too.
    pub waived: Vec<std::path::PathBuf>,
    /// Outcomes the run must reject: unwaived failures and stale waivers.
    pub failures: Vec<(std::path::PathBuf, String)>,
}

impl StageReport {
    /// Whether this report accounts for every discovered path exactly once.
    pub fn covers(&self, paths: &[std::path::PathBuf]) -> bool {
        self.total == paths.len()
            && self.passed + self.failed == self.total
            && self.failures.iter().all(|(path, _)| paths.contains(path))
    }

    /// Build a per-path outcome map for a completed stage report. Paths that
    /// are absent from the failure list are treated as passing; this matches
    /// the runner's convention that only failed tests are recorded with a
    /// reason. Used by determinism regression guards to compare batched
    /// outcomes against individual runs.
    pub fn outcomes(
        report: &StageReport,
        paths: &[std::path::PathBuf],
    ) -> std::collections::HashMap<std::path::PathBuf, TestOutcome> {
        let mut indexed = std::collections::HashMap::new();
        for path in paths {
            indexed.insert(path.clone(), TestOutcome::Pass);
        }
        for (path, _) in &report.failures {
            indexed.insert(
                path.clone(),
                TestOutcome::Fail {
                    reason: format!("reported failure for {}", path.display()),
                },
            );
        }
        indexed
    }
}

/// Discover JavaScript test files recursively in deterministic path order.
pub fn discover_js_files<P: AsRef<Path>>(root: P) -> Result<Vec<std::path::PathBuf>, String> {
    let mut files = Vec::new();
    collect_js_files(root.as_ref(), &mut files)?;
    files.sort();
    Ok(files)
}

fn collect_js_files(directory: &Path, files: &mut Vec<std::path::PathBuf>) -> Result<(), String> {
    for entry in std::fs::read_dir(directory)
        .map_err(|error| format!("test262 directory read failed: {error}"))?
    {
        let path = entry
            .map_err(|error| format!("test262 directory entry failed: {error}"))?
            .path();
        if path.is_dir() {
            collect_js_files(&path, files)?;
        } else if path.extension().is_some_and(|extension| extension == "js")
            && !path
                .file_name()
                .is_some_and(|name| name.to_string_lossy().ends_with("_FIXTURE.js"))
        {
            // `*_FIXTURE.js` files are harness fixtures, not runnable tests.
            files.push(path);
        }
    }
    Ok(())
}

/// Project variant outcomes to the file outcome. Identical failures retain
/// their exact reason for pinned Node-waiver matching; records retain labels.
pub fn aggregate_variants(outcomes: &[VariantOutcome]) -> TestOutcome {
    if outcomes.is_empty() {
        return TestOutcome::Fail {
            reason: "test variant inventory is empty".into(),
        };
    }
    let failures: Vec<_> = outcomes
        .iter()
        .filter_map(|record| match &record.outcome {
            TestOutcome::Pass => None,
            TestOutcome::Fail { reason } => Some((record.variant, reason)),
        })
        .collect();
    let Some((_, first)) = failures.first() else {
        return TestOutcome::Pass;
    };
    let reason = if failures.iter().all(|(_, reason)| reason == first) {
        (*first).clone()
    } else {
        failures
            .iter()
            .map(|(variant, reason)| format!("{}: {reason}", variant.name()))
            .collect::<Vec<_>>()
            .join("\n")
    };
    TestOutcome::Fail { reason }
}

// Links the runtime layer crates (quench-layers).
extern crate quench_layers;

#[cfg(test)]
mod tests {
    use super::TestMetadata;

    #[test]
    fn variant_aggregation_preserves_waiver_reasons_and_rejects_missing_records() {
        use super::{TestOutcome, TestVariant, VariantOutcome, aggregate_variants};
        let failed = |variant, reason: &str| VariantOutcome {
            variant,
            outcome: TestOutcome::Fail {
                reason: reason.into(),
            },
            compilation: None,
        };
        assert_eq!(
            aggregate_variants(&[
                failed(TestVariant::Sloppy, "known failure"),
                failed(TestVariant::Strict, "known failure")
            ]),
            TestOutcome::Fail {
                reason: "known failure".into()
            }
        );
        assert!(
            matches!(aggregate_variants(&[failed(TestVariant::Sloppy, "known"), failed(TestVariant::Strict, "different")]), TestOutcome::Fail { reason } if reason.contains("sloppy: known") && reason.contains("strict: different"))
        );
        assert!(matches!(aggregate_variants(&[]), TestOutcome::Fail { .. }));
    }

    #[test]
    fn metadata_selects_required_execution_variants() {
        use super::TestVariant::*;
        for (flags, expected) in [
            ("", vec![Sloppy, Strict]),
            ("onlyStrict", vec![Strict]),
            ("noStrict", vec![Sloppy]),
            ("module", vec![Module]),
            ("raw", vec![Raw]),
        ] {
            let source = format!("/*---\nflags: [{flags}]\n---*/");
            assert_eq!(TestMetadata::parse(&source).unwrap().variants(), expected);
        }
    }

    #[test]
    fn metadata_skips_copyright_block_before_frontmatter() {
        let source = "/* copyright */\n/*---\nincludes: [sm/non262-strict-shell.js]\nflags: [onlyStrict]\n---*/\n";
        let metadata = TestMetadata::parse(source).expect("metadata parses");
        assert_eq!(metadata.includes, vec!["sm/non262-strict-shell.js"]);
        assert!(metadata.only_strict);
    }

    #[test]
    fn metadata_after_executable_preamble_controls_variants() {
        let source = "#! comment\u{2029}{\n}\n/*---\nflags: [raw]\n---*/\n";
        let metadata = TestMetadata::parse(source).expect("metadata parses");
        assert_eq!(metadata.variants(), vec![super::TestVariant::Raw]);
    }
}
