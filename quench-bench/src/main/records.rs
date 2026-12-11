use crate::*;

#[derive(Clone)]
pub(crate) struct EngineSpec {
    pub(crate) name: &'static str,
    pub(crate) executable: PathBuf,
    pub(crate) argv: Vec<String>,
    pub(crate) env: BTreeMap<String, String>,
    pub(crate) version: String,
    pub(crate) jit_mode: &'static str,
    pub(crate) jit_proof_command: Vec<String>,
    pub(crate) jit_proof: String,
    pub(crate) executable_sha256: String,
    /// Whether the engine exposes `WebAssembly`, probed with its measurement arguments.
    pub(crate) webassembly: bool,
}

#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct EngineRecord {
    pub(crate) name: String,
    pub(crate) executable: String,
    pub(crate) executable_sha256: String,
    pub(crate) version: String,
    pub(crate) argv: Vec<String>,
    pub(crate) environment: BTreeMap<String, String>,
    pub(crate) inherits_environment: bool,
    pub(crate) jit_mode: String,
    pub(crate) jit_proof_command: Vec<String>,
    pub(crate) jit_proof: String,
    #[serde(default = "webassembly_assumed")]
    pub(crate) webassembly: bool,
}

/// Reports written before the probe existed measured only engines that ran every fixture.
pub(crate) fn webassembly_assumed() -> bool {
    true
}

#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct Artifact {
    pub(crate) path: String,
    pub(crate) size_bytes: Option<u64>,
    pub(crate) modified_unix_ns: Option<u128>,
    pub(crate) sha256: Option<String>,
}

#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct EngineSummary {
    pub(crate) median_score: Option<f64>,
    pub(crate) median_max_rss_bytes: Option<u64>,
    pub(crate) valid_samples: usize,
}

#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct Sample {
    pub(crate) status: i32,
    pub(crate) timed_out: bool,
    pub(crate) wall_ns: u128,
    pub(crate) peak_rss_bytes: Option<u64>,
    pub(crate) score: Option<f64>,
    pub(crate) instructions: Option<u64>,
    pub(crate) cycles: Option<u64>,
    pub(crate) page_faults: Option<u64>,
    pub(crate) page_reclaims: Option<u64>,
    pub(crate) involuntary_context_switches: Option<u64>,
    #[serde(default)]
    pub(crate) host_before: Option<HostSnapshot>,
    #[serde(default)]
    pub(crate) host_after: Option<HostSnapshot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) contention: Option<contention::Assessment>,
    pub(crate) stdout: String,
    pub(crate) stderr: String,
}

#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct HostSnapshot {
    pub(crate) captured_unix_ns: u128,
    pub(crate) load_average: Option<LoadAverage>,
    pub(crate) load_average_error: Option<String>,
    pub(crate) top_cpu_consumers: Vec<CpuConsumer>,
    pub(crate) process_list_error: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
pub(crate) struct LoadAverage {
    pub(crate) one_minute: f64,
    pub(crate) five_minutes: f64,
    pub(crate) fifteen_minutes: f64,
}

#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct CpuConsumer {
    pub(crate) pid: u32,
    pub(crate) cpu_percent: f64,
    pub(crate) command: String,
}

impl Sample {
    pub(crate) fn valid(&self) -> bool {
        self.status == 0
            && !self.timed_out
            && self.score.is_some_and(f64::is_finite)
            && self.peak_rss_bytes.is_some_and(|rss| rss > 0)
    }

    pub(crate) fn valid_fixed_work(&self, plan: FixedWorkPlan, iterations: usize) -> bool {
        let marker = fixed_work_marker(plan, iterations);
        let marker_count = self
            .stdout
            .lines()
            .filter(|line| line.starts_with(FIXED_WORK_MARKER_PREFIX))
            .count();
        self.status == 0
            && !self.timed_out
            && self.score.is_none()
            && self.peak_rss_bytes.is_some_and(|rss| rss > 0)
            && marker_count == FIXED_WORK_MARKER_COUNT
            && self.stdout.lines().any(|line| line == marker)
    }
}

#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct RoundRecord {
    pub(crate) round: usize,
    pub(crate) execution_order: Vec<String>,
    pub(crate) samples: BTreeMap<String, Sample>,
}

#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct FixtureRecord {
    pub(crate) source: Artifact,
    pub(crate) valid: bool,
    pub(crate) output_equal: bool,
    pub(crate) summaries: BTreeMap<String, EngineSummary>,
    /// Engines that cannot run the fixture, with the reason; they are not measured on it.
    #[serde(default)]
    pub(crate) unsupported_engines: BTreeMap<String, String>,
    pub(crate) rounds: Vec<RoundRecord>,
}

#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct SuiteRecord {
    pub(crate) schema: u32,
    #[serde(default)]
    pub(crate) suite: Suite,
    #[serde(default)]
    pub(crate) jit_mode: JitMode,
    /// Runs with JIT counters/reporting enabled are diagnostic, not score
    /// qualification measurements.
    #[serde(default)]
    pub(crate) jit_diagnostics: bool,
    /// Experimental bounded root compilation; never qualification mode.
    #[serde(default)]
    pub(crate) jit_wasm_root: Option<u32>,
    /// Experimental interpreter-to-native single-root mode; never qualification mode.
    #[serde(default)]
    pub(crate) jit_wasm_root_only: bool,
    /// Starts from one selected Wasm root and then promotes hot fallback callees.
    #[serde(default)]
    pub(crate) jit_wasm_root_first: bool,
    /// Starts Wasm functions in the interpreter and promotes hot roots only.
    #[serde(default)]
    pub(crate) jit_wasm_selective: bool,
    /// Paired GCC-Wasm diagnostic for selective CallKnown handoff.
    #[serde(default)]
    pub(crate) jit_wasm_selective_ab: bool,
    pub(crate) created_unix_ns: u128,
    pub(crate) rounds_requested: usize,
    pub(crate) timeout_ms: u64,
    pub(crate) source_revision: String,
    pub(crate) source_dirty: bool,
    pub(crate) corpus: CorpusRecord,
    pub(crate) host: HostRecord,
    /// Whether the quench under test is a release build; score bars from other builds are not qualifying.
    #[serde(default)]
    pub(crate) quench_release_build: bool,
    pub(crate) engines: Vec<EngineRecord>,
    pub(crate) suite_inputs: Vec<Artifact>,
    /// The exact canonical fixture selection, including unfinished checkpoint runs.
    #[serde(default)]
    pub(crate) selected_fixtures: Vec<String>,
    pub(crate) fixtures: BTreeMap<String, FixtureRecord>,
    pub(crate) complete: bool,
    pub(crate) qualification_ready: bool,
}

#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct CorpusRecord {
    pub(crate) pinned_revision: Option<String>,
    pub(crate) checkout_revision: Option<String>,
    pub(crate) checkout_clean: bool,
    pub(crate) fixture_set_matches: bool,
}

#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct HostRecord {
    pub(crate) uname: String,
    pub(crate) rustc: String,
    pub(crate) model: Option<String>,
    pub(crate) memory_bytes: Option<u64>,
    pub(crate) memory_limit_bytes: Option<u64>,
    pub(crate) cpu_quota: Option<String>,
    #[serde(default)]
    pub(crate) logical_cpus: Option<usize>,
    pub(crate) process_metrics_backend: String,
}

#[derive(Clone, Copy, Serialize)]
pub(crate) struct FixedWorkPlan {
    pub(crate) fixture: &'static str,
    pub(crate) suite: &'static str,
    pub(crate) benchmark_count: usize,
    pub(crate) iterations_per_benchmark: usize,
}

impl FixedWorkPlan {
    pub(crate) fn total_run_calls(self) -> usize {
        self.benchmark_count * self.iterations_per_benchmark
    }
}

#[derive(Clone, Serialize)]
pub(crate) struct FixedWorkSummary {
    pub(crate) work: FixedWorkProcessSummary,
    pub(crate) setup_only: FixedWorkProcessSummary,
    pub(crate) marginal_per_run: FixedWorkPerRunSummary,
}

#[derive(Clone, Serialize)]
pub(crate) struct FixedWorkProcessSummary {
    pub(crate) median_wall_ns: Option<u128>,
    pub(crate) median_cycles: Option<u64>,
    pub(crate) median_instructions: Option<u64>,
    pub(crate) median_max_rss_bytes: Option<u64>,
    pub(crate) valid_samples: usize,
    pub(crate) clean_samples: usize,
}

#[derive(Clone, Serialize)]
pub(crate) struct FixedWorkPerRunSummary {
    pub(crate) median_wall_ns: Option<f64>,
    pub(crate) median_cycles: Option<f64>,
    pub(crate) median_instructions: Option<f64>,
    pub(crate) paired_samples: usize,
    pub(crate) clean_paired_samples: usize,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum FixedWorkSampleKind {
    Work,
    SetupOnly,
}

#[derive(Clone, Serialize)]
pub(crate) struct FixedWorkExecution {
    pub(crate) engine: String,
    pub(crate) sample: FixedWorkSampleKind,
}

#[derive(Clone, Serialize)]
pub(crate) struct FixedWorkRound {
    pub(crate) round: usize,
    pub(crate) execution_order: Vec<FixedWorkExecution>,
    #[serde(default)]
    pub(crate) rejected_attempts: Vec<FixedWorkRoundAttempt>,
    pub(crate) selected_attempt: usize,
    pub(crate) samples: BTreeMap<String, Sample>,
    pub(crate) setup_only_samples: BTreeMap<String, Sample>,
}

#[derive(Clone, Serialize)]
pub(crate) struct FixedWorkRoundAttempt {
    pub(crate) attempt: usize,
    pub(crate) execution_order: Vec<FixedWorkExecution>,
    pub(crate) samples: BTreeMap<String, Sample>,
    pub(crate) setup_only_samples: BTreeMap<String, Sample>,
}

#[derive(Clone, Serialize)]
pub(crate) struct FixedWorkFixtureRecord {
    pub(crate) source: Artifact,
    pub(crate) materialized_source: Artifact,
    pub(crate) setup_only_source: Artifact,
    pub(crate) plan: FixedWorkPlan,
    pub(crate) valid: bool,
    pub(crate) output_equal: bool,
    pub(crate) clean_rounds: usize,
    pub(crate) summaries: BTreeMap<String, FixedWorkSummary>,
    pub(crate) rounds: Vec<FixedWorkRound>,
}

#[derive(Clone, Serialize)]
pub(crate) struct FixedWorkReport {
    pub(crate) schema: u32,
    pub(crate) measurement_mode: String,
    pub(crate) created_unix_ns: u128,
    pub(crate) rounds_requested: usize,
    pub(crate) timeout_ms: u64,
    pub(crate) source_revision: String,
    pub(crate) source_dirty: bool,
    pub(crate) corpus: CorpusRecord,
    pub(crate) host: HostRecord,
    pub(crate) contention_policy: contention::Policy,
    pub(crate) measurement_runner: Artifact,
    pub(crate) engines: Vec<EngineRecord>,
    pub(crate) suite_inputs: Vec<Artifact>,
    pub(crate) fixtures: BTreeMap<String, FixedWorkFixtureRecord>,
    pub(crate) complete: bool,
    pub(crate) qualification_ready: bool,
}
