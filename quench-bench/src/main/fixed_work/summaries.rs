//! Validity and summary rules for fixed-work rounds: paired samples, process summaries and
//! marginal per-run deltas.
use super::*;

pub(crate) fn fixed_work_attempt_is_valid(
    attempt: &FixedWorkRoundAttempt,
    engines: &[EngineSpec],
    plan: FixedWorkPlan,
) -> bool {
    !attempt.samples.is_empty()
        && attempt.samples.len() == attempt.setup_only_samples.len()
        && attempt
            .samples
            .values()
            .all(|sample| sample.valid_fixed_work(plan, plan.iterations_per_benchmark))
        && attempt
            .setup_only_samples
            .values()
            .all(|sample| sample.valid_fixed_work(plan, 0))
        && fixed_work_sample_outputs_equal(&attempt.samples, engines)
        && fixed_work_sample_outputs_equal(&attempt.setup_only_samples, engines)
}

pub(crate) fn fixed_work_sample_outputs_equal(
    samples: &BTreeMap<String, Sample>,
    engines: &[EngineSpec],
) -> bool {
    let Some(first) = engines.first().and_then(|engine| samples.get(engine.name)) else {
        return false;
    };
    engines.iter().all(|engine| {
        samples.get(engine.name).is_some_and(|sample| {
            sample.status == first.status
                && semantic_output(&sample.stdout) == semantic_output(&first.stdout)
        })
    })
}

pub(crate) fn fixed_work_summary(
    rounds: &[FixedWorkRound],
    engine: &str,
    plan: FixedWorkPlan,
) -> FixedWorkSummary {
    let work_samples = rounds
        .iter()
        .filter_map(|round| round.samples.get(engine))
        .filter(|sample| sample.valid_fixed_work(plan, plan.iterations_per_benchmark))
        .collect::<Vec<_>>();
    let setup_only_samples = rounds
        .iter()
        .filter_map(|round| round.setup_only_samples.get(engine))
        .filter(|sample| sample.valid_fixed_work(plan, 0))
        .collect::<Vec<_>>();
    let marginal_per_run = fixed_work_marginal_summary(rounds, engine, plan);
    FixedWorkSummary {
        work: fixed_work_process_summary(&work_samples),
        setup_only: fixed_work_process_summary(&setup_only_samples),
        marginal_per_run,
    }
}

pub(crate) fn fixed_work_process_summary(samples: &[&Sample]) -> FixedWorkProcessSummary {
    let clean_samples = samples
        .iter()
        .copied()
        .filter(|sample| contention::sample_is_clean(sample))
        .collect::<Vec<_>>();
    FixedWorkProcessSummary {
        median_wall_ns: median_u128(clean_samples.iter().map(|sample| sample.wall_ns).collect()),
        median_cycles: median_u64(
            clean_samples
                .iter()
                .filter_map(|sample| sample.cycles)
                .collect(),
        ),
        median_instructions: median_u64(
            clean_samples
                .iter()
                .filter_map(|sample| sample.instructions)
                .collect(),
        ),
        median_max_rss_bytes: median_u64(
            samples
                .iter()
                .filter_map(|sample| sample.peak_rss_bytes)
                .collect(),
        ),
        valid_samples: samples.len(),
        clean_samples: clean_samples.len(),
    }
}

pub(crate) fn fixed_work_marginal_summary(
    rounds: &[FixedWorkRound],
    engine: &str,
    plan: FixedWorkPlan,
) -> FixedWorkPerRunSummary {
    let work_calls = plan.total_run_calls() as f64;
    let mut wall_deltas = Vec::new();
    let mut cycle_deltas = Vec::new();
    let mut instruction_deltas = Vec::new();
    let mut paired_samples = 0;
    for round in rounds {
        let Some((work, setup_only)) = valid_fixed_work_pair(round, engine, plan) else {
            continue;
        };
        paired_samples += 1;
        if !contention::sample_is_clean(work) || !contention::sample_is_clean(setup_only) {
            continue;
        }
        wall_deltas.push((work.wall_ns as f64 - setup_only.wall_ns as f64) / work_calls);
        if let Some(delta) = per_run_delta(work.cycles, setup_only.cycles, work_calls) {
            cycle_deltas.push(delta);
        }
        if let Some(delta) = per_run_delta(work.instructions, setup_only.instructions, work_calls) {
            instruction_deltas.push(delta);
        }
    }
    let clean_paired_samples = wall_deltas.len();
    FixedWorkPerRunSummary {
        median_wall_ns: median_f64(wall_deltas),
        median_cycles: median_f64(cycle_deltas),
        median_instructions: median_f64(instruction_deltas),
        paired_samples,
        clean_paired_samples,
    }
}

fn valid_fixed_work_pair<'a>(
    round: &'a FixedWorkRound,
    engine: &str,
    plan: FixedWorkPlan,
) -> Option<(&'a Sample, &'a Sample)> {
    let work = round.samples.get(engine)?;
    let setup_only = round.setup_only_samples.get(engine)?;
    (work.valid_fixed_work(plan, plan.iterations_per_benchmark)
        && setup_only.valid_fixed_work(plan, 0))
    .then_some((work, setup_only))
}

fn per_run_delta(work: Option<u64>, setup: Option<u64>, work_calls: f64) -> Option<f64> {
    Some((work? as f64 - setup? as f64) / work_calls)
}
