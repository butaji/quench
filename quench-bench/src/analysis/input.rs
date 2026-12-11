use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Deserialize)]
pub(super) struct SuiteInput {
    pub(super) schema: u32,
    #[serde(default)]
    pub(super) suite: crate::Suite,
    #[serde(default)]
    pub(super) jit_mode: crate::JitMode,
    #[serde(default)]
    pub(super) jit_diagnostics: bool,
    #[serde(default)]
    pub(super) jit_wasm_root: Option<u32>,
    #[serde(default)]
    pub(super) jit_wasm_root_only: bool,
    #[serde(default)]
    pub(super) jit_wasm_root_first: bool,
    #[serde(default)]
    pub(super) jit_wasm_selective: bool,
    #[serde(default)]
    pub(super) jit_wasm_selective_ab: bool,
    pub(super) rounds_requested: usize,
    pub(super) timeout_ms: u64,
    pub(super) source_revision: String,
    pub(super) source_dirty: bool,
    pub(super) host: HostInput,
    pub(super) corpus: CorpusInput,
    pub(super) engines: Vec<EngineInput>,
    pub(super) suite_inputs: Vec<ArtifactInput>,
    pub(super) fixtures: BTreeMap<String, FixtureInput>,
    pub(super) complete: bool,
    pub(super) qualification_ready: bool,
    #[serde(default)]
    pub(super) quench_release_build: bool,
}

#[derive(Clone, Deserialize, Serialize)]
pub(super) struct HostInput {
    pub(super) uname: String,
    pub(super) rustc: String,
    pub(super) model: Option<String>,
    pub(super) memory_bytes: Option<u64>,
    pub(super) memory_limit_bytes: Option<u64>,
    pub(super) cpu_quota: Option<String>,
    pub(super) process_metrics_backend: String,
}

#[derive(Deserialize)]
pub(super) struct CorpusInput {
    pub(super) pinned_revision: Option<String>,
    pub(super) checkout_revision: Option<String>,
    pub(super) checkout_clean: bool,
    pub(super) fixture_set_matches: bool,
}

#[derive(Clone, Deserialize, Serialize)]
pub(super) struct EngineInput {
    pub(super) name: String,
    pub(super) executable: String,
    pub(super) executable_sha256: String,
    pub(super) version: String,
    pub(super) argv: Vec<String>,
    pub(super) environment: BTreeMap<String, String>,
    pub(super) inherits_environment: bool,
    pub(super) jit_mode: String,
    pub(super) jit_proof_command: Vec<String>,
    pub(super) jit_proof: String,
}

#[derive(Deserialize)]
pub(super) struct FixtureInput {
    pub(super) source: ArtifactInput,
    pub(super) valid: bool,
    pub(super) output_equal: bool,
    /// Engines that cannot run the fixture; they are neither measured nor bars on it.
    #[serde(default)]
    pub(super) unsupported_engines: BTreeMap<String, String>,
    pub(super) rounds: Vec<RoundInput>,
}

#[derive(Clone, Deserialize, Serialize)]
pub(super) struct ArtifactInput {
    pub(super) path: String,
    pub(super) size_bytes: Option<u64>,
    pub(super) modified_unix_ns: Option<u128>,
    pub(super) sha256: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct RoundInput {
    pub(super) round: usize,
    pub(super) execution_order: Vec<String>,
    pub(super) samples: BTreeMap<String, SampleInput>,
}

#[derive(Deserialize)]
pub(super) struct SampleInput {
    pub(super) status: i32,
    pub(super) timed_out: bool,
    pub(super) wall_ns: u128,
    pub(super) peak_rss_bytes: Option<u64>,
    pub(super) score: Option<f64>,
    #[serde(default)]
    pub(super) stdout: String,
}
