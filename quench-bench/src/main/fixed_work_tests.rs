use super::{
    FIXED_WORK_PLANS, FIXTURES, FixedWorkPlan, HostSnapshot, LoadAverage, Sample, contention,
    fixed_work_marker, fixed_work_runner, parse_cpu_consumers, parse_load_average,
};
use std::collections::BTreeMap;

#[test]
fn fixed_work_plan_covers_each_fixture_once_with_positive_work() {
    let planned = FIXED_WORK_PLANS
        .iter()
        .map(|plan| plan.fixture)
        .collect::<Vec<_>>();
    assert_eq!(planned, FIXTURES);
    assert!(FIXED_WORK_PLANS.iter().all(|plan| {
        !plan.suite.is_empty()
            && plan.benchmark_count > 0
            && plan.iterations_per_benchmark > 0
            && plan.total_run_calls() > 0
    }));
}

#[test]
fn fixed_work_runner_keeps_setup_run_and_teardown_order_explicit() {
    let plan = *FIXED_WORK_PLANS
        .iter()
        .find(|plan| plan.fixture == "splay.js")
        .unwrap();
    let runner = fixed_work_runner(plan, plan.iterations_per_benchmark);
    let setup = runner.find("__quenchFixedBenchmark.Setup();").unwrap();
    let iterations = format!("__quenchFixedRun < {}", plan.iterations_per_benchmark);
    let run_loop = runner.find(&iterations).unwrap();
    let run_call = runner.find("__quenchFixedBenchmark.run();").unwrap();
    let teardown = runner.find("__quenchFixedBenchmark.TearDown();").unwrap();
    let marker = runner
        .find(&fixed_work_marker(plan, plan.iterations_per_benchmark))
        .unwrap();
    assert!(setup < run_loop && run_loop < run_call && run_call < teardown && teardown < marker);
    assert!(runner.contains("finally"));
    assert!(!runner.contains("RunSuites"));
    assert!(!runner.contains("Date"));

    let setup_only = fixed_work_runner(plan, 0);
    assert!(setup_only.contains("__quenchFixedRun < 0"));
    assert!(setup_only.contains(&fixed_work_marker(plan, 0)));
}

#[test]
fn fixed_work_summary_uses_paired_setup_only_differences() {
    let plan = FixedWorkPlan {
        fixture: "crypto.js",
        suite: "Crypto",
        benchmark_count: 2,
        iterations_per_benchmark: 5,
    };
    let rounds = [(100, 99), (220, 100), (160, 159)]
        .into_iter()
        .enumerate()
        .map(
            |(round, (work_cycles, setup_cycles))| super::FixedWorkRound {
                round,
                execution_order: Vec::new(),
                rejected_attempts: Vec::new(),
                selected_attempt: 0,
                samples: BTreeMap::from([(
                    "quench".into(),
                    fixed_work_sample(plan, 5, work_cycles),
                )]),
                setup_only_samples: BTreeMap::from([(
                    "quench".into(),
                    fixed_work_sample(plan, 0, setup_cycles),
                )]),
            },
        )
        .collect::<Vec<_>>();

    let summary = super::fixed_work_summary(&rounds, "quench", plan);

    assert_eq!(summary.marginal_per_run.median_cycles, Some(0.1));
    assert_eq!(summary.marginal_per_run.median_instructions, Some(0.1));
    assert_eq!(summary.marginal_per_run.paired_samples, 3);
    assert_eq!(summary.work.median_cycles, Some(160));
    assert_eq!(summary.setup_only.median_cycles, Some(100));
}

#[test]
fn fixed_work_sample_requires_completion_marker_without_a_score() {
    let plan = FixedWorkPlan {
        fixture: "crypto.js",
        suite: "Crypto",
        benchmark_count: 2,
        iterations_per_benchmark: 10,
    };
    let sample = marker_sample(plan, plan.iterations_per_benchmark);
    assert!(sample.valid_fixed_work(plan, plan.iterations_per_benchmark));

    let scored_sample = Sample {
        score: Some(1.0),
        ..sample
    };
    assert!(!scored_sample.valid_fixed_work(plan, plan.iterations_per_benchmark));
    let mut wrong_plan = plan;
    wrong_plan.iterations_per_benchmark += 1;
    let wrong_marker = marker_sample(wrong_plan, wrong_plan.iterations_per_benchmark);
    assert!(!wrong_marker.valid_fixed_work(plan, plan.iterations_per_benchmark));
}

/// A scoreless sample whose stdout carries the completion marker for `plan` at `iterations`.
fn marker_sample(plan: FixedWorkPlan, iterations: usize) -> Sample {
    Sample {
        status: 0,
        timed_out: false,
        wall_ns: 1,
        peak_rss_bytes: Some(1),
        score: None,
        instructions: Some(2),
        cycles: Some(3),
        page_faults: None,
        page_reclaims: None,
        involuntary_context_switches: None,
        host_before: None,
        host_after: None,
        contention: None,
        stdout: format!("{}\n", fixed_work_marker(plan, iterations)),
        stderr: String::new(),
    }
}

fn fixed_work_sample(plan: FixedWorkPlan, iterations: usize, cycles: u64) -> Sample {
    Sample {
        status: 0,
        timed_out: false,
        wall_ns: cycles as u128,
        peak_rss_bytes: Some(1),
        score: None,
        instructions: Some(cycles),
        cycles: Some(cycles),
        page_faults: None,
        page_reclaims: None,
        involuntary_context_switches: Some(1),
        host_before: Some(HostSnapshot {
            captured_unix_ns: 0,
            load_average: Some(LoadAverage {
                one_minute: 0.0,
                five_minutes: 0.0,
                fifteen_minutes: 0.0,
            }),
            load_average_error: None,
            top_cpu_consumers: Vec::new(),
            process_list_error: None,
        }),
        host_after: Some(HostSnapshot {
            captured_unix_ns: 1,
            load_average: Some(LoadAverage {
                one_minute: 0.0,
                five_minutes: 0.0,
                fifteen_minutes: 0.0,
            }),
            load_average_error: None,
            top_cpu_consumers: Vec::new(),
            process_list_error: None,
        }),
        contention: Some(contention::verified_clean_assessment()),
        stdout: format!("{}\n", fixed_work_marker(plan, iterations)),
        stderr: String::new(),
    }
}

#[test]
fn load_average_parser_accepts_sysctl_and_proc_formats() {
    assert_eq!(
        parse_load_average("{ 1.25 2.50 3.75 }\n"),
        Some(LoadAverage {
            one_minute: 1.25,
            five_minutes: 2.50,
            fifteen_minutes: 3.75,
        })
    );
    assert_eq!(
        parse_load_average("1.25 2.50 3.75 2/100 1234\n"),
        Some(LoadAverage {
            one_minute: 1.25,
            five_minutes: 2.50,
            fifteen_minutes: 3.75,
        })
    );
    assert_eq!(parse_load_average("1.25 2.50"), None);
    assert_eq!(parse_load_average("NaN 2 3"), None);
}

#[test]
fn cpu_process_parser_keeps_the_sorted_top_five() {
    let input = (1..=7)
        .rev()
        .map(|pid| format!("{pid} {pid}.0 R process-{pid}\n"))
        .collect::<String>();
    let input = format!("{input}99 999.0 Z rustc-zombie\n");
    let consumers = parse_cpu_consumers(&input);
    assert_eq!(consumers.len(), 5);
    assert_eq!(consumers[0].pid, 7);
    assert_eq!(consumers[0].cpu_percent, 7.0);
    assert_eq!(consumers[0].command, "process-7");
    assert!(consumers.iter().all(|consumer| consumer.pid != 99));
}
