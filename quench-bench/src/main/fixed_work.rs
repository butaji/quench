//! The fixed-work measurement: each fixture's plan, the rounds that run every engine on the same
//! fixed work, their validity and their summaries.
use super::*;

#[path = "fixed_work/summaries.rs"]
mod summaries;
pub(super) use summaries::*;

pub(super) fn fixed_work_plan(file: &Path) -> FixedWorkPlan {
    let Some(plan) = file
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| FIXED_WORK_PLANS.iter().find(|plan| plan.fixture == name))
        .copied()
    else {
        fail(&format!("no fixed-work plan for {}", file.display()));
    };
    let expected = Path::new(SUITE_DIR).join(plan.fixture);
    let selected_path = file.canonicalize().unwrap_or_else(|error| {
        fail(&format!(
            "cannot resolve fixed-work fixture {}: {error}",
            file.display()
        ))
    });
    let expected_path = expected.canonicalize().unwrap_or_else(|error| {
        fail(&format!(
            "cannot resolve fixed-work corpus input {}: {error}",
            expected.display()
        ))
    });
    if selected_path != expected_path {
        fail("fixed-work plans are restricted to the pinned V8-v7 fixtures");
    }
    plan
}

pub(super) fn fixed_work_runner(plan: FixedWorkPlan, iterations: usize) -> String {
    format!(
        r#"
var __quenchFixedSuites = BenchmarkSuite.suites;
var __quenchFixedPrint = typeof console !== "undefined" && typeof console.log === "function"
  ? console.log.bind(console)
  : print;
if (__quenchFixedSuites.length !== {suite_count}) throw new Error("fixed-work suite count mismatch");
var __quenchFixedSuite = __quenchFixedSuites[0];
if (__quenchFixedSuite.name !== "{suite}") throw new Error("fixed-work suite name mismatch");
if (__quenchFixedSuite.benchmarks.length !== {benchmark_count}) throw new Error("fixed-work benchmark count mismatch");
for (var __quenchFixedIndex = 0; __quenchFixedIndex < __quenchFixedSuite.benchmarks.length; __quenchFixedIndex++) {{
  var __quenchFixedBenchmark = __quenchFixedSuite.benchmarks[__quenchFixedIndex];
  __quenchFixedBenchmark.Setup();
  try {{
    for (var __quenchFixedRun = 0; __quenchFixedRun < {iterations}; __quenchFixedRun++) {{
      __quenchFixedBenchmark.run();
    }}
  }} finally {{
    __quenchFixedBenchmark.TearDown();
  }}
}}
__quenchFixedPrint("{marker_prefix}{suite}:{benchmark_count}:{iterations}");
"#,
        suite = plan.suite,
        suite_count = FIXED_WORK_SUITE_COUNT,
        marker_prefix = FIXED_WORK_MARKER_PREFIX,
        benchmark_count = plan.benchmark_count,
        iterations = iterations,
    )
}

pub(super) fn fixed_work_marker(plan: FixedWorkPlan, iterations: usize) -> String {
    format!(
        "{}{}:{}:{}",
        FIXED_WORK_MARKER_PREFIX, plan.suite, plan.benchmark_count, iterations
    )
}

pub(super) fn run_fixed_work_report(
    options: &Options,
    files: &[PathBuf],
    engines: &[EngineSpec],
    engine_records: Vec<EngineRecord>,
    source_revision: String,
    source_dirty: bool,
) -> FixedWorkReport {
    let host = host_identity();
    let fixtures = run_fixed_work_fixtures(options, files, engines, &host);
    let complete = fixed_work_complete(&fixtures);
    FixedWorkReport {
        schema: FIXED_WORK_REPORT_SCHEMA,
        measurement_mode: FIXED_WORK_MEASUREMENT_MODE.into(),
        created_unix_ns: now_ns(),
        rounds_requested: options.rounds,
        timeout_ms: options.timeout_ms,
        source_revision,
        source_dirty,
        corpus: corpus_record(Suite::V8V7, files),
        host,
        contention_policy: contention::POLICY,
        measurement_runner: artifact(&env::current_exe().expect("current benchmark executable")),
        engines: engine_records,
        suite_inputs: Suite::V8V7.inputs(),
        fixtures,
        complete,
        qualification_ready: false,
    }
}

fn run_fixed_work_fixtures(
    options: &Options,
    files: &[PathBuf],
    engines: &[EngineSpec],
    host: &HostRecord,
) -> BTreeMap<String, FixedWorkFixtureRecord> {
    let mut fixtures = BTreeMap::new();
    for file in files {
        let plan = fixed_work_plan(file);
        let record = run_fixed_work_fixture(
            file,
            plan,
            engines,
            options.rounds,
            options.timeout_ms,
            host,
        );
        report_fixture_progress(file, &record, options.rounds);
        fixtures.insert(file.display().to_string(), record);
    }
    fixtures
}

fn report_fixture_progress(file: &Path, record: &FixedWorkFixtureRecord, rounds: usize) {
    eprintln!(
        "{}: fixed work {} ({}/{} valid rounds, {}/{} clean rounds, {} iterations per benchmark)",
        file.display(),
        if record.valid && record.output_equal {
            "valid"
        } else {
            "invalid"
        },
        record
            .rounds
            .iter()
            .filter(|round| fixed_work_round_is_valid(round, record.plan))
            .count(),
        rounds,
        record.clean_rounds,
        rounds,
        record.plan.iterations_per_benchmark,
    );
}

fn fixed_work_complete(fixtures: &BTreeMap<String, FixedWorkFixtureRecord>) -> bool {
    !fixtures.is_empty()
        && fixtures
            .values()
            .all(|fixture| fixture.valid && fixture.output_equal)
}

fn materialize_fixed_work_sources(file: &Path, plan: FixedWorkPlan) -> (PathBuf, PathBuf) {
    let runner = fixed_work_runner(plan, plan.iterations_per_benchmark);
    let setup_only_runner = fixed_work_runner(plan, 0);
    (
        materialize_with_runner(file, runner.as_bytes()),
        materialize_with_runner(file, setup_only_runner.as_bytes()),
    )
}

fn run_fixed_work_rounds(
    temporary: &Path,
    setup_only_temporary: &Path,
    engines: &[EngineSpec],
    plan: FixedWorkPlan,
    rounds: usize,
    timeout_ms: u64,
    host: &HostRecord,
) -> Vec<FixedWorkRound> {
    let mut results = run_initial_fixed_work_rounds(
        temporary,
        setup_only_temporary,
        engines,
        plan,
        rounds,
        timeout_ms,
    );
    let references = contention::assess_rounds(&mut results, engines, plan, host);
    retry_contended_rounds(
        &mut results,
        temporary,
        setup_only_temporary,
        engines,
        plan,
        timeout_ms,
        host,
        &references,
    );
    results
}

fn run_initial_fixed_work_rounds(
    temporary: &Path,
    setup_only_temporary: &Path,
    engines: &[EngineSpec],
    plan: FixedWorkPlan,
    rounds: usize,
    timeout_ms: u64,
) -> Vec<FixedWorkRound> {
    let mut results = Vec::with_capacity(rounds);
    for round in 0..rounds {
        let attempt = run_fixed_work_attempt(
            temporary,
            setup_only_temporary,
            engines,
            round,
            0,
            timeout_ms,
        );
        results.push(FixedWorkRound {
            round,
            execution_order: attempt.execution_order,
            rejected_attempts: Vec::new(),
            selected_attempt: 0,
            samples: attempt.samples,
            setup_only_samples: attempt.setup_only_samples,
        });
        if !fixed_work_round_is_valid(results.last().unwrap(), plan) {
            break;
        }
    }
    results
}

pub(super) fn run_fixed_work_fixture(
    file: &Path,
    plan: FixedWorkPlan,
    engines: &[EngineSpec],
    rounds: usize,
    timeout_ms: u64,
    host: &HostRecord,
) -> FixedWorkFixtureRecord {
    let (temporary, setup_only_temporary) = materialize_fixed_work_sources(file, plan);
    let materialized_source = artifact(&temporary);
    let setup_only_source = artifact(&setup_only_temporary);
    let results = run_fixed_work_rounds(
        &temporary,
        &setup_only_temporary,
        engines,
        plan,
        rounds,
        timeout_ms,
        host,
    );
    let _ = fs::remove_file(temporary);
    let _ = fs::remove_file(setup_only_temporary);
    let valid = fixed_work_fixture_valid(&results, rounds, plan);
    let output_equal = fixed_work_outputs_equal(&results, engines);
    let summaries = fixed_work_fixture_summaries(&results, engines, plan);
    FixedWorkFixtureRecord {
        source: artifact(file),
        materialized_source,
        setup_only_source,
        plan,
        valid,
        output_equal,
        clean_rounds: results
            .iter()
            .filter(|round| contention::round_is_clean(round))
            .count(),
        summaries,
        rounds: results,
    }
}

fn fixed_work_fixture_valid(
    results: &[FixedWorkRound],
    rounds: usize,
    plan: FixedWorkPlan,
) -> bool {
    results.len() == rounds
        && results
            .iter()
            .all(|round| fixed_work_round_is_valid(round, plan))
}

fn fixed_work_fixture_summaries(
    results: &[FixedWorkRound],
    engines: &[EngineSpec],
    plan: FixedWorkPlan,
) -> BTreeMap<String, FixedWorkSummary> {
    engines
        .iter()
        .map(|engine| {
            (
                engine.name.to_string(),
                fixed_work_summary(results, engine.name, plan),
            )
        })
        .collect()
}

pub(super) fn fixed_work_outputs_equal(rounds: &[FixedWorkRound], engines: &[EngineSpec]) -> bool {
    rounds.iter().all(|round| {
        fixed_work_sample_outputs_equal(&round.samples, engines)
            && fixed_work_sample_outputs_equal(&round.setup_only_samples, engines)
    })
}

pub(super) fn fixed_work_round_is_valid(round: &FixedWorkRound, plan: FixedWorkPlan) -> bool {
    !round.samples.is_empty()
        && round.samples.len() == round.setup_only_samples.len()
        && round
            .samples
            .values()
            .all(|sample| sample.valid_fixed_work(plan, plan.iterations_per_benchmark))
        && round
            .setup_only_samples
            .values()
            .all(|sample| sample.valid_fixed_work(plan, 0))
}

pub(super) fn run_fixed_work_attempt(
    work_source: &Path,
    setup_only_source: &Path,
    engines: &[EngineSpec],
    round: usize,
    attempt: usize,
    timeout_ms: u64,
) -> FixedWorkRoundAttempt {
    let order = rotated_order(engines, round + attempt);
    let mut samples = BTreeMap::new();
    let mut setup_only_samples = BTreeMap::new();
    let mut execution_order = Vec::new();
    for engine in &order {
        let work_first = (round + attempt).is_multiple_of(FIXED_WORK_SAMPLE_ORDER_PERIOD);
        for kind in fixed_work_sample_order(work_first) {
            let sample =
                run_fixed_work_sample(engine, kind, work_source, setup_only_source, timeout_ms);
            execution_order.push(FixedWorkExecution {
                engine: engine.name.to_string(),
                sample: kind,
            });
            match kind {
                FixedWorkSampleKind::Work => {
                    samples.insert(engine.name.to_string(), sample);
                }
                FixedWorkSampleKind::SetupOnly => {
                    setup_only_samples.insert(engine.name.to_string(), sample);
                }
            }
        }
    }
    FixedWorkRoundAttempt {
        attempt,
        execution_order,
        samples,
        setup_only_samples,
    }
}

fn run_fixed_work_sample(
    engine: &EngineSpec,
    kind: FixedWorkSampleKind,
    work_source: &Path,
    setup_only_source: &Path,
    timeout_ms: u64,
) -> Sample {
    let source = match kind {
        FixedWorkSampleKind::Work => work_source,
        FixedWorkSampleKind::SetupOnly => setup_only_source,
    };
    let mut sample = run(engine, &[source.as_os_str().to_owned()], timeout_ms);
    sample.score = v8_v7_score(&sample.stdout);
    sample
}

fn fixed_work_sample_order(work_first: bool) -> [FixedWorkSampleKind; 2] {
    if work_first {
        [FixedWorkSampleKind::Work, FixedWorkSampleKind::SetupOnly]
    } else {
        [FixedWorkSampleKind::SetupOnly, FixedWorkSampleKind::Work]
    }
}

/// Adopts a clean retry attempt as the round's selected samples; any other attempt is rejected.
fn adopt_clean_attempt(round: &mut FixedWorkRound, attempt: FixedWorkRoundAttempt) -> bool {
    if !contention::attempt_is_clean(&attempt) {
        round.rejected_attempts.push(attempt);
        return false;
    }
    if round.selected_attempt == 0 {
        round.rejected_attempts.push(FixedWorkRoundAttempt {
            attempt: 0,
            execution_order: round.execution_order.clone(),
            samples: round.samples.clone(),
            setup_only_samples: round.setup_only_samples.clone(),
        });
    }
    round.selected_attempt = attempt.attempt;
    round.execution_order = attempt.execution_order.clone();
    round.samples = attempt.samples;
    round.setup_only_samples = attempt.setup_only_samples;
    true
}

pub(super) fn retry_contended_rounds(
    rounds: &mut [FixedWorkRound],
    work_source: &Path,
    setup_only_source: &Path,
    engines: &[EngineSpec],
    plan: FixedWorkPlan,
    timeout_ms: u64,
    host: &HostRecord,
    references: &contention::References,
) {
    for round in rounds {
        for attempt_index in 1..=contention::MAX_RETRIES {
            if !contention::round_needs_retry(round) {
                break;
            }
            let mut attempt = run_fixed_work_attempt(
                work_source,
                setup_only_source,
                engines,
                round.round,
                attempt_index,
                timeout_ms,
            );
            contention::assess_attempt(&mut attempt, engines, references, host);
            if !fixed_work_attempt_is_valid(&attempt, engines, plan) {
                round.rejected_attempts.push(attempt);
                continue;
            }
            if adopt_clean_attempt(round, attempt) {
                break;
            }
        }
        round
            .rejected_attempts
            .sort_by_key(|attempt| attempt.attempt);
    }
}
