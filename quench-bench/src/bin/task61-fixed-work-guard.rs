//! Fixed-work guard for the task61 gate: starts, resumes and reports a checkpoint that
//! decides whether a change passes the pinned V8-v7 fixtures.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeMap, path::PathBuf};

#[path = "task61-fixed-work-guard/cli.rs"]
mod cli;
#[path = "task61-fixed-work-guard/decision.rs"]
mod decision;
#[path = "task61-fixed-work-guard/driver.rs"]
mod driver;
#[path = "task61-fixed-work-guard/statistics.rs"]
mod statistics;
#[path = "task61-fixed-work-guard/store.rs"]
mod store;
#[cfg(test)]
#[path = "task61-fixed-work-guard/tests.rs"]
mod tests;
#[path = "task61-fixed-work-guard/validate.rs"]
mod validate;

use cli::*;
use decision::*;
use driver::*;
use statistics::*;
use store::*;
use validate::*;

const CHECKPOINT_SCHEMA: u32 = 2;
const FIXED_WORK_REPORT_SCHEMA: u64 = 5;
const MIN_CLEAN_PAIRS: usize = 7;
const TOP_UP_ROUNDS: usize = 7;
const MAX_TOP_UP_BATCHES_PER_FIXTURE: usize = 2;
const MIN_INSTRUCTION_FALLBACK_PAIRS: usize = 11;
const INSTRUCTION_AA_BAND_PERCENT: f64 = 0.14;
const MAX_RSS_INCREASE_PERCENT: f64 = 0.5;
const BOOTSTRAP_REPLICATES: usize = 20_000;
const BOOTSTRAP_INTERVAL_PERCENT: f64 = 95.0;
const BOOTSTRAP_SEED: u64 = 0x61F1_7ED5_2026_1010;
const BASELINE_ENGINE: &str = "quench_baseline";
const CANDIDATE_ENGINE: &str = "quench_candidate";

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum ChangeKind {
    SemanticNeutralMetadataOrDispatch,
    Layout,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum BatchState {
    Planned,
    Complete,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct FileIdentity {
    path: PathBuf,
    sha256: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct EngineIdentity {
    path: PathBuf,
    sha256: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct TopUpBatch {
    fixture: String,
    ordinal: usize,
    rounds: usize,
    report: PathBuf,
    state: BatchState,
    report_sha256: Option<String>,
    runner_exit_code: Option<i32>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct Checkpoint {
    schema: u32,
    created_unix_ns: u128,
    updated_unix_ns: u128,
    change_kind: ChangeKind,
    minimum_clean_pairs: usize,
    top_up_rounds: usize,
    maximum_top_up_batches_per_fixture: usize,
    instruction_aa_band_percent: f64,
    maximum_rss_increase_percent: f64,
    measurement_runner: FileIdentity,
    baseline: EngineIdentity,
    candidate: EngineIdentity,
    timeout_ms: u64,
    source_revision: String,
    source_dirty: bool,
    corpus: Value,
    suite_inputs: Value,
    initial_report: FileIdentity,
    top_up_batches: Vec<TopUpBatch>,
}

#[derive(Serialize)]
struct DecisionReport<'a> {
    schema: u32,
    checkpoint: &'a Checkpoint,
    reports: Vec<FileIdentity>,
    fixtures: BTreeMap<String, FixtureDecision>,
    pending_fixtures: Vec<String>,
    all_fixtures_classified: bool,
    overall: String,
}

#[derive(Serialize)]
struct FixtureDecision {
    clean_pairs: usize,
    valid_pairs: usize,
    cycles: MetricDecision,
    instructions: MetricDecision,
    max_rss: MetricDecision,
    classification: String,
}

#[derive(Serialize)]
struct MetricDecision {
    median_percent: Option<f64>,
    interval_95_percent: Option<[f64; 2]>,
    samples: usize,
    status: String,
}

#[derive(Clone, Copy)]
struct Pair {
    clean: bool,
    cycle_percent: Option<f64>,
    instruction_percent: Option<f64>,
    rss_percent: Option<f64>,
}

enum CommandLine {
    Start {
        report: PathBuf,
        checkpoint: PathBuf,
        change_kind: ChangeKind,
    },
    Resume {
        checkpoint: PathBuf,
    },
    Status {
        checkpoint: PathBuf,
    },
}

fn main() {
    const ERROR_EXIT_CODE: i32 = 2;
    if let Err(error) = run(parse_args()) {
        eprintln!("task61-fixed-work-guard: {error}");
        std::process::exit(ERROR_EXIT_CODE);
    }
}

fn run(command: CommandLine) -> Result<(), String> {
    match command {
        CommandLine::Start {
            report,
            checkpoint,
            change_kind,
        } => {
            if checkpoint.exists() {
                return Err(format!(
                    "checkpoint already exists: {}; use resume",
                    checkpoint.display()
                ));
            }
            let initial = read_json(&report)?;
            validate_report(&initial, None)?;
            let mut state = checkpoint_from_report(&report, &initial, change_kind)?;
            state.created_unix_ns = now_ns();
            state.updated_unix_ns = state.created_unix_ns;
            let decision = make_decision(&state)?;
            write_checkpoint(&checkpoint, &state)?;
            write_decision(&checkpoint, &decision)?;
            println!("{}", serde_json::to_string_pretty(&decision).unwrap());
            Ok(())
        }
        CommandLine::Resume { checkpoint } => {
            let state = read_checkpoint(&checkpoint)?;
            validate_checkpoint(&state)?;
            drive(&checkpoint, state)
        }
        CommandLine::Status { checkpoint } => {
            let state = read_checkpoint(&checkpoint)?;
            validate_checkpoint(&state)?;
            let decision = make_decision(&state)?;
            write_decision(&checkpoint, &decision)?;
            println!("{}", serde_json::to_string_pretty(&decision).unwrap());
            Ok(())
        }
    }
}
