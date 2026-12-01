//! Standalone ECMA-262 conformance runner boundary.
//!
//! This crate owns runner outcomes and dispatch.
//!
//! It is the sole owner of test262 metadata, exact harness composition,
//! staging selection, and expected-completion classification. The runtime is
//! treated as an external JavaScript engine and is never given test262 policy.
use std::path::Path;

mod harness_cache;
pub mod ratchet;
pub mod reporting;
mod runner_support;
pub use runner_support::{
    WORK_BATCH, cached_harness as harness_sources, negative as classify_test_outcome,
    outcome as execution_outcome, required_timeout_ms, script_source, select_files, worker_jobs,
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

use quench_runtime::{ExecutionMode, JitMode};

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
/// process's (`JitMode::set_process_mode`), the one mapping `quench` uses.
pub fn take_execution_mode<T: PartialEq<str>>(args: &mut Vec<T>) -> ExecutionMode {
    let native = args.iter().any(|arg| arg == AOT_FLAG);
    args.retain(|arg| arg != AOT_FLAG);
    let jit = JitMode::FLAGGED
        .iter()
        .find(|(_, flag)| args.iter().any(|arg| arg == *flag))
        .map_or_else(JitMode::default, |(mode, _)| *mode);
    args.retain(|arg| !JitMode::FLAGGED.iter().any(|(_, flag)| arg == *flag));
    jit.set_process_mode();
    if native {
        ExecutionMode::NativeOnly
    } else {
        jit.execution_mode()
    }
}

/// The name reports and logs give `mode`: `no-jit`, the tier alone that runs (`b-jit`, `u-jit`, `q-jit`) or `jit`, or `aot`.
pub fn execution_mode_name(mode: ExecutionMode) -> &'static str {
    match mode {
        ExecutionMode::Interpreted => JitMode::Interp.name(),
        ExecutionMode::Compiled => JitMode::process().name(),
        ExecutionMode::NativeOnly => "aot",
    }
}

pub fn execution_mode_flag(mode: ExecutionMode) -> Option<&'static str> {
    match mode {
        ExecutionMode::Interpreted => JitMode::Interp.flag(),
        ExecutionMode::Compiled => JitMode::process().flag(),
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

/// Runner metadata needed before dispatching one test.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct TestMetadata {
    /// Whether the test must execute as an ES module.
    pub is_module: bool,
    /// Whether the test uses the asynchronous `$DONE` completion protocol.
    pub is_async: bool,
    /// Whether the test must run without default or declared harness sources.
    pub is_raw: bool,
    /// Whether the runner must prepend a strict directive.
    pub only_strict: bool,
    /// A script explicitly excluded from the strict variant.
    pub no_strict: bool,
    /// Harness files requested by the test, in declaration order.
    pub includes: Vec<String>,
    /// Expected early/runtime error phase, when the test is negative.
    pub negative_phase: Option<String>,
    /// Expected error constructor name, when the test is negative.
    pub negative_type: Option<String>,
    /// Whether the host permits the main agent to block in Atomics.wait.
    pub can_block: bool,
    /// Feature gates declared by the test frontmatter.
    pub features: Vec<String>,
}

#[derive(Clone, Copy)]
enum MetadataList {
    Flags,
    Includes,
    Features,
}

impl TestMetadata {
    pub fn variants(&self) -> Vec<TestVariant> {
        if self.is_module {
            vec![TestVariant::Module]
        } else if self.is_raw {
            vec![TestVariant::Raw]
        } else if self.only_strict {
            vec![TestVariant::Strict]
        } else if self.no_strict {
            vec![TestVariant::Sloppy]
        } else {
            vec![TestVariant::Sloppy, TestVariant::Strict]
        }
    }
    /// Parse the small YAML subset used for dispatch decisions.
    pub fn parse(source: &str) -> Result<Self, String> {
        // Test262 includes a pair of legacy fixtures with bare CR line
        // endings. Normalize only metadata parsing; preserve the original
        // source bytes for execution and Function#toString semantics.
        let normalized = source.replace('\r', "\n");
        let frontmatter = extract_frontmatter(&normalized)?;
        let mut metadata = Self::default();
        let mut flags = Vec::new();
        let mut in_negative = false;
        let mut list = None;
        for line in frontmatter.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with("flags:") {
                flags.extend(list_after_colon(trimmed));
                list = Some(MetadataList::Flags);
                in_negative = false;
            } else if trimmed.starts_with("includes:") {
                metadata.includes.extend(list_after_colon(trimmed));
                list = Some(MetadataList::Includes);
                in_negative = false;
            } else if trimmed.starts_with("features:") {
                metadata.features.extend(list_after_colon(trimmed));
                list = Some(MetadataList::Features);
                in_negative = false;
            } else if trimmed == "negative:" {
                list = None;
                in_negative = true;
            } else if in_negative && trimmed.starts_with("phase:") {
                metadata.negative_phase = value_after_colon(trimmed);
            } else if in_negative && trimmed.starts_with("type:") {
                metadata.negative_type = value_after_colon(trimmed);
            } else if let Some(item) = trimmed.strip_prefix("-") {
                if let Some(value) = list_item(item) {
                    match list {
                        Some(MetadataList::Flags) => flags.push(value),
                        Some(MetadataList::Includes) => metadata.includes.push(value),
                        Some(MetadataList::Features) => metadata.features.push(value),
                        None => {}
                    }
                }
            } else if !trimmed.is_empty() && !line.starts_with(' ') {
                list = None;
                in_negative = false;
            }
        }
        metadata.is_module = flags.iter().any(|flag| flag == "module");
        metadata.is_async = flags.iter().any(|flag| flag == "async");
        metadata.is_raw = flags.iter().any(|flag| flag == "raw");
        metadata.only_strict = flags.iter().any(|flag| flag == "onlyStrict");
        metadata.no_strict = flags.iter().any(|flag| flag == "noStrict");
        metadata.can_block = flags.iter().any(|flag| flag == "CanBlockIsTrue");
        Ok(metadata)
    }
}

fn extract_frontmatter(source: &str) -> Result<&str, String> {
    // Test262's packaging and lint tools search the source for frontmatter,
    // including cases whose executable preamble precedes that metadata.
    let Some((_, body)) = source.split_once("/*---") else {
        return Ok("");
    };
    let Some(end_offset) = body.find("---*/") else {
        return Err("unterminated test262 frontmatter".into());
    };
    Ok(&body[..end_offset])
}

fn value_after_colon(line: &str) -> Option<String> {
    line.split_once(':')
        .map(|(_, value)| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn list_after_colon(line: &str) -> Vec<String> {
    let Some((_, raw)) = line.split_once(':') else {
        return Vec::new();
    };
    raw.trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .split(',')
        .filter_map(list_item)
        .collect()
}

fn list_item(item: &str) -> Option<String> {
    let item = item.trim().trim_matches(['\'', '"']);
    (!item.is_empty()).then(|| item.to_string())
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

/// Runner parameterized over the engine host implementation.
pub struct Test262Runner<H: Test262Host> {
    host: H,
}

impl<H: Test262Host> Test262Runner<H> {
    /// Account for every variant; a failure never suppresses the remaining variant.
    pub fn run_file_variants_with_cache(
        &mut self,
        path: &Path,
        cache: &mut HarnessCache,
    ) -> Result<Vec<VariantOutcome>, String> {
        self.run_file_selected_variants(path, cache, None)
    }

    /// Select only a variant declared by the original test metadata.
    pub fn run_file_variant_with_cache(
        &mut self,
        path: &Path,
        cache: &mut HarnessCache,
        variant: TestVariant,
    ) -> Result<VariantOutcome, String> {
        self.run_file_selected_variants(path, cache, Some(variant))?
            .pop()
            .ok_or_else(|| "selected variant produced no outcome".into())
    }

    fn run_file_selected_variants(
        &mut self,
        path: &Path,
        cache: &mut HarnessCache,
        selected: Option<TestVariant>,
    ) -> Result<Vec<VariantOutcome>, String> {
        let source = std::fs::read_to_string(path)
            .map_err(|error| format!("test262 read failed: {error}"))?;
        let mut metadata = TestMetadata::parse(&source)?;
        let variants = metadata.variants();
        if selected.is_some_and(|variant| !variants.contains(&variant)) {
            return Err("variant is not declared by test metadata".into());
        }
        let harness = runner_support::cached_harness(&metadata, cache)?;
        let mut outcomes = Vec::new();
        for variant in variants
            .into_iter()
            .filter(|variant| selected.is_none_or(|selected| selected == *variant))
        {
            metadata.only_strict = variant == TestVariant::Strict;
            let outcome = runner_support::negative(
                self.dispatch_test_at(&harness, &source, &metadata, Some(path)),
                &metadata,
            );
            outcomes.push(VariantOutcome {
                variant,
                outcome,
                compilation: self.host.native_compilation().cloned(),
            });
        }
        Ok(outcomes)
    }
    /// Create a runner around an engine host.
    pub fn new(host: H) -> Self {
        Self { host }
    }

    /// Run one script test source.
    pub fn run_script(&mut self, source: &str) -> TestOutcome {
        runner_support::outcome(self.host.run_script(source))
    }

    /// Run one module test source.
    pub fn run_module_script(&mut self, source: &str) -> TestOutcome {
        runner_support::outcome(self.host.run_module_script(source))
    }

    /// Parse dispatch metadata and run one complete test source.
    pub fn run_test(&mut self, source: &str) -> Result<TestOutcome, String> {
        let metadata = TestMetadata::parse(source)?;
        Ok(runner_support::negative(
            self.dispatch_test(&[], source, &metadata),
            &metadata,
        ))
    }

    /// Load requested harness files, compose them with the test, and dispatch.
    pub fn run_test_with_harness<F>(
        &mut self,
        source: &str,
        mut load: F,
    ) -> Result<TestOutcome, String>
    where
        F: FnMut(&str) -> Result<String, String>,
    {
        let metadata = TestMetadata::parse(source)?;
        let harness = runner_support::harness(&metadata, &mut load)?;
        let harness = harness.iter().map(String::as_str).collect::<Vec<_>>();
        Ok(runner_support::negative(
            self.dispatch_test(&harness, source, &metadata),
            &metadata,
        ))
    }

    /// Compose a test with cached harness sources without copying their text.
    pub fn run_test_with_cache(
        &mut self,
        source: &str,
        cache: &mut HarnessCache,
    ) -> Result<TestOutcome, String> {
        let metadata = TestMetadata::parse(source)?;
        let harness = runner_support::cached_harness(&metadata, cache)?;
        Ok(runner_support::negative(
            self.dispatch_test(&harness, source, &metadata),
            &metadata,
        ))
    }

    /// Compose a test with cached harness sources using pre-parsed metadata.
    pub fn run_test_with_cache_and_metadata(
        &mut self,
        source: &str,
        metadata: &TestMetadata,
        cache: &mut HarnessCache,
    ) -> Result<TestOutcome, String> {
        let harness = runner_support::cached_harness(metadata, cache)?;
        Ok(runner_support::negative(
            self.dispatch_test(&harness, source, metadata),
            metadata,
        ))
    }

    /// Compose a test with cached harness sources, pre-parsed metadata, and a
    /// source-file location so module tests can resolve their imports.
    pub fn run_test_with_cache_metadata_and_path(
        &mut self,
        source: &str,
        metadata: &TestMetadata,
        path: &Path,
        cache: &mut HarnessCache,
    ) -> Result<TestOutcome, String> {
        let harness = runner_support::cached_harness(metadata, cache)?;
        Ok(runner_support::negative(
            self.dispatch_test_at(&harness, source, metadata, Some(path)),
            metadata,
        ))
    }

    /// Read and execute one test262 source file.
    pub fn run_file<P: AsRef<Path>>(&mut self, path: P) -> Result<TestOutcome, String> {
        let source = std::fs::read_to_string(path.as_ref())
            .map_err(|error| format!("test262 read failed: {error}"))?;
        self.run_test(&source)
    }

    /// Read one test262 file and compose its requested harness files.
    pub fn run_file_with_harness<P, F>(
        &mut self,
        path: P,
        mut load: F,
    ) -> Result<TestOutcome, String>
    where
        P: AsRef<Path>,
        F: FnMut(&str) -> Result<String, String>,
    {
        let path = path.as_ref();
        let source = std::fs::read_to_string(path)
            .map_err(|error| format!("test262 read failed: {error}"))?;
        let metadata = TestMetadata::parse(&source)?;
        let harness = runner_support::harness(&metadata, &mut load)?;
        let harness = harness.iter().map(String::as_str).collect::<Vec<_>>();
        Ok(runner_support::negative(
            self.dispatch_test_at(&harness, &source, &metadata, Some(path)),
            &metadata,
        ))
    }

    /// Read one test262 file and compose it with cached harness sources.
    pub fn run_file_with_cache<P>(
        &mut self,
        path: P,
        cache: &mut HarnessCache,
    ) -> Result<TestOutcome, String>
    where
        P: AsRef<Path>,
    {
        let source = std::fs::read_to_string(path.as_ref())
            .map_err(|error| format!("test262 read failed: {error}"))?;
        self.run_test_with_cache_at(&source, path.as_ref(), cache)
    }

    fn run_test_with_cache_at(
        &mut self,
        source: &str,
        path: &Path,
        cache: &mut HarnessCache,
    ) -> Result<TestOutcome, String> {
        let metadata = TestMetadata::parse(source)?;
        let harness = runner_support::cached_harness(&metadata, cache)?;
        Ok(runner_support::negative(
            self.dispatch_test_at(&harness, source, &metadata, Some(path)),
            &metadata,
        ))
    }

    /// Run files in iterator order and collect all outcomes.
    pub fn run_files<I, P>(&mut self, paths: I) -> Result<StageReport, String>
    where
        I: IntoIterator<Item = P>,
        P: AsRef<Path>,
    {
        let mut report = StageReport::default();
        for input in paths {
            let path = input.as_ref().to_path_buf();
            report.total += 1;
            let outcome = match self.run_file(&path) {
                Ok(outcome) => outcome,
                Err(reason) => TestOutcome::Fail { reason },
            };
            runner_support::record(&mut report, path, outcome);
        }
        Ok(report)
    }

    /// Run files in iterator order with the same harness loader for each file.
    pub fn run_files_with_harness<I, P, F>(
        &mut self,
        paths: I,
        mut load: F,
    ) -> Result<StageReport, String>
    where
        I: IntoIterator<Item = P>,
        P: AsRef<Path>,
        F: FnMut(&str) -> Result<String, String>,
    {
        let mut report = StageReport::default();
        for input in paths {
            let path = input.as_ref().to_path_buf();
            report.total += 1;
            let outcome = match self.run_file_with_harness(&path, &mut load) {
                Ok(outcome) => outcome,
                Err(reason) => TestOutcome::Fail { reason },
            };
            runner_support::record(&mut report, path, outcome);
        }
        Ok(report)
    }

    /// Run files in iterator order with one shared, zero-copy harness cache.
    pub fn run_files_with_cache<I, P>(
        &mut self,
        paths: I,
        cache: &mut HarnessCache,
    ) -> Result<StageReport, String>
    where
        I: IntoIterator<Item = P>,
        P: AsRef<Path>,
    {
        self.run_files_with_cache_impl(paths, cache, None)
    }

    /// Run files with a cached harness and cap collected failure samples.
    pub fn run_files_with_cache_limited<I, P>(
        &mut self,
        paths: I,
        cache: &mut HarnessCache,
        max_failures: usize,
    ) -> Result<StageReport, String>
    where
        I: IntoIterator<Item = P>,
        P: AsRef<Path>,
    {
        self.run_files_with_cache_impl(paths, cache, Some(max_failures))
    }

    fn run_files_with_cache_impl<I, P>(
        &mut self,
        paths: I,
        cache: &mut HarnessCache,
        max_failures: Option<usize>,
    ) -> Result<StageReport, String>
    where
        I: IntoIterator<Item = P>,
        P: AsRef<Path>,
    {
        let mut report = StageReport::default();
        for input in paths {
            let path = input.as_ref().to_path_buf();
            report.total += 1;
            let outcome = match self.run_file_with_cache(&path, cache) {
                Ok(outcome) => outcome,
                Err(reason) => TestOutcome::Fail { reason },
            };
            let keep_failures = match max_failures {
                Some(max) => report.failures.len() < max,
                None => true,
            };
            if keep_failures {
                runner_support::record(&mut report, path, outcome);
            } else {
                runner_support::count(&mut report, outcome);
            }
        }
        Ok(report)
    }

    fn dispatch_test(
        &mut self,
        harness: &[&str],
        source: &str,
        metadata: &TestMetadata,
    ) -> TestOutcome {
        self.dispatch_test_at(harness, source, metadata, None)
    }

    fn dispatch_test_at(
        &mut self,
        harness: &[&str],
        source: &str,
        metadata: &TestMetadata,
        path: Option<&Path>,
    ) -> TestOutcome {
        self.host.configure(metadata);
        // Harness fidelity is absolute: dispatch the composed sources unchanged.
        if metadata.is_module {
            if let Some(path) = path {
                return runner_support::outcome(
                    self.host.run_harnessed_module_at(harness, source, path),
                );
            }
            return runner_support::outcome(self.host.run_harnessed_module(harness, source));
        }
        let result = if let Some(path) = path {
            self.host
                .run_harnessed_script_at(harness, source, metadata.only_strict, path)
        } else {
            self.host
                .run_harnessed_script(harness, source, metadata.only_strict)
        };
        runner_support::outcome(result)
    }
}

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

// Links the runtime layer crates (quench-layers).
extern crate quench_layers;
