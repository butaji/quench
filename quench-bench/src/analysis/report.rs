use super::input::{ArtifactInput, EngineInput, HostInput, SampleInput};
use super::{BOOTSTRAP_BASE_SEED, BOOTSTRAP_INTERVAL_LEVEL, BOOTSTRAP_REPLICATES};
use crate::jetstream::SubScores;
use crate::sub_scores::PeerKind;
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Serialize)]
pub(super) struct AnalysisReport {
    pub(super) schema: u32,
    pub(super) created_unix_ns: u128,
    pub(super) input_report_path: String,
    pub(super) input_report_sha256: String,
    pub(super) suite: crate::Suite,
    pub(super) jit_mode: crate::JitMode,
    pub(super) quench_bench_binary: ArtifactInput,
    pub(super) source_revision: String,
    pub(super) source_dirty: bool,
    pub(super) corpus_revision: String,
    pub(super) timeout_ms: u64,
    pub(super) host: HostInput,
    pub(super) engine_provenance: Vec<EngineInput>,
    pub(super) rounds_per_fixture: usize,
    pub(super) analysis_runtime: String,
    pub(super) minimum_score_ratio: f64,
    pub(super) maximum_rss_ratio: f64,
    pub(super) suite_inputs: Vec<ArtifactInput>,
    pub(super) bootstrap: BootstrapMethod,
    pub(super) quench_release_build: bool,
    pub(super) fixtures: BTreeMap<String, FixtureAnalysis>,
    pub(super) qualified: bool,
}

#[derive(Serialize)]
pub(super) struct DiagnosticAnalysisReport {
    pub(super) schema: u32,
    pub(super) report_kind: &'static str,
    pub(super) created_unix_ns: u128,
    pub(super) input_report_path: String,
    pub(super) input_report_sha256: String,
    pub(super) suite: crate::Suite,
    pub(super) jit_mode: crate::JitMode,
    pub(super) quench_bench_binary: ArtifactInput,
    pub(super) source_revision: String,
    pub(super) source_dirty: bool,
    pub(super) corpus_revision: String,
    pub(super) timeout_ms: u64,
    pub(super) host: HostInput,
    pub(super) engine_provenance: Vec<EngineInput>,
    pub(super) rounds_per_fixture: usize,
    pub(super) analysis_runtime: String,
    pub(super) suite_inputs: Vec<ArtifactInput>,
    pub(super) bootstrap: BootstrapMethod,
    pub(super) fixtures: BTreeMap<String, DiagnosticFixtureAnalysis>,
    /// This experiment is diagnostic and can never qualify a runtime.
    pub(super) qualified: bool,
}

#[derive(Serialize)]
pub(super) struct BootstrapMethod {
    name: &'static str,
    interval_level: f64,
    replicates: usize,
    base_seed: String,
    resampling: &'static str,
    statistic: &'static str,
    interval: &'static str,
}

impl BootstrapMethod {
    pub(super) fn new(resampling: &'static str, statistic: &'static str) -> Self {
        Self {
            name: "paired percentile bootstrap of median log-ratios, reported as ratios",
            interval_level: BOOTSTRAP_INTERVAL_LEVEL,
            replicates: BOOTSTRAP_REPLICATES,
            base_seed: format!("0x{BOOTSTRAP_BASE_SEED:016x}"),
            resampling,
            statistic,
            interval: "exponentiated linear-interpolated log-ratio percentiles",
        }
    }
}

#[derive(Serialize)]
pub(super) struct FixtureAnalysis {
    pub(super) input_sha256: String,
    pub(super) paired_rounds: usize,
    pub(super) raw_rounds: Vec<RoundEvidence>,
    pub(super) engine_medians: BTreeMap<String, EngineMedians>,
    pub(super) comparisons: BTreeMap<String, PairAnalysis>,
    pub(super) qualified: bool,
    /// Quench's sub-score kind against the best peer; absent when sub-scores are not printed.
    pub(super) kind: Option<PeerKind>,
}

#[derive(Serialize)]
pub(super) struct DiagnosticFixtureAnalysis {
    pub(super) input_sha256: String,
    pub(super) paired_rounds: usize,
    pub(super) raw_rounds: Vec<RoundEvidence>,
    pub(super) engine_medians: BTreeMap<String, EngineMedians>,
    pub(super) comparisons: BTreeMap<String, DiagnosticPairAnalysis>,
    pub(super) qualified: bool,
}

#[derive(Serialize)]
pub(super) struct DiagnosticPairAnalysis {
    pub(super) candidate_engine: String,
    pub(super) reference_engine: String,
    pub(super) score: DiagnosticMetricAnalysis,
    pub(super) max_rss: DiagnosticMetricAnalysis,
}

#[derive(Serialize)]
pub(super) struct DiagnosticMetricAnalysis {
    pub(super) candidate_median: f64,
    pub(super) reference_median: f64,
    pub(super) median_ratio: f64,
    pub(super) paired_ratio_interval_95: [f64; 2],
    pub(super) interval_excludes_tie: bool,
    pub(super) seed: String,
}

#[derive(Serialize)]
pub(super) struct RoundEvidence {
    pub(super) round: usize,
    pub(super) execution_order: Vec<String>,
    pub(super) samples: BTreeMap<String, RawSample>,
}

#[derive(Serialize)]
pub(super) struct RawSample {
    status: i32,
    timed_out: bool,
    wall_ns: u128,
    score: f64,
    pub(super) sub_scores: Option<SubScores>,
    peak_rss_bytes: u64,
}

impl RawSample {
    pub(super) fn of(path: &str, sample: &SampleInput, score: f64, peak_rss_bytes: u64) -> Self {
        Self {
            status: sample.status,
            timed_out: sample.timed_out,
            wall_ns: sample.wall_ns,
            score,
            sub_scores: crate::jetstream::sub_scores(Path::new(path), &sample.stdout),
            peak_rss_bytes,
        }
    }
}

#[derive(Serialize)]
pub(super) struct EngineMedians {
    pub(super) score: f64,
    pub(super) max_rss_bytes: f64,
}

#[derive(Serialize)]
pub(super) struct PairAnalysis {
    pub(super) score: MetricAnalysis,
    pub(super) max_rss: MetricAnalysis,
    pub(super) qualified: bool,
}

#[derive(Serialize)]
pub(super) struct MetricAnalysis {
    pub(super) quench_median: f64,
    pub(super) comparator_median: f64,
    pub(super) median_ratio: f64,
    pub(super) paired_ratio_interval_95: [f64; 2],
    pub(super) interval_excludes_tie: bool,
    pub(super) seed: String,
}
