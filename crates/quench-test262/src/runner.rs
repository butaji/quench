//! The test262 runner: dispatches composed test sources to a `Test262Host`.

use std::path::Path;

use super::*;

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
