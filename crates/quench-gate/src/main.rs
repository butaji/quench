//! `quench-gate`: the single definition of green. It runs the build check, the exact lint
//! ratchets, every library test (with and without debug assertions), the C-parity gate and the conformance suites, in
//! that order, prints a summary table and exits nonzero if any step failed.
//!
//! usage: quench-gate [--quick] [--jobs N] [--record] [--only STEP] [--strict] [--suites]
//! `--quick` runs only the link-order, lint and C-parity steps; `--record` writes the C-parity
//! ceilings that have no value yet; `--only STEP` (or a bare step name, `quench-gate aot`) runs one
//! step, e.g. `--only ir-budget`. `--strict` and `--suites` are the AOT step's options (`aot.rs`).

mod aot;
mod build;
mod c_bound;
mod config;
mod cost_law;
mod conformance;
mod cparity;
mod debug;
mod differential;
mod ir;
mod ledger;
mod ir_budget;
mod ir_floor;
mod ir_predict;
mod known_lists;
mod link_order;
mod lint;
mod no_jit_ir;
mod op_budget;
mod oracle;
mod owners;
mod process;
mod ratchet;
mod runtime_tests;
mod startup;
mod step;
mod suite_budgets;
mod suite_order;
mod tier_order;
mod tiers;

use std::process::ExitCode;

use config::Config;
use ratchet::COMMENT;
use step::{Lane, Outcome, Step, Verdict};

/// The exit status of a run that was asked for something it cannot do.
const USAGE_ERROR: u8 = 2;

/// A step of the gate: its name, the lane that decides whether `--quick` runs it, and its run.
const fn step(name: &'static str, lane: Lane, run: fn(&Config) -> Verdict) -> Step {
    Step { name, lane, run }
}

const STEPS: [Step; 17] = [
    step("build", Lane::Blocking, build::run),
    step("link-order", Lane::Quick, link_order::run),
    step("lint", Lane::Quick, lint::run),
    step("known-lists", Lane::Quick, known_lists::run),
    step("library", Lane::Full, oracle::run),
    step("debug", Lane::Full, debug::run),
    step("c-parity", Lane::Quick, cparity::run),
    step("tier-order", Lane::Full, tier_order::run),
    step("no-jit-ir", Lane::Full, no_jit_ir::run),
    step("ir-budget", Lane::Quick, ir_budget::run),
    step("ir-predict", Lane::Full, ir_predict::run),
    step("js3-budgets", Lane::Full, suite_budgets::run_js3),
    step("ds-budgets", Lane::Full, suite_budgets::run_ds),
    step("conformance", Lane::Full, conformance::run),
    step("differential", Lane::Full, differential::run),
    step("aot", Lane::Full, aot::run),
    step("startup", Lane::Full, startup::run),
];

/// Runs the selected steps in order, stopping after a blocking step fails.
fn run(config: &Config) -> Vec<Outcome> {
    let mut outcomes = Vec::new();
    let selected = |step: &&Step| match &config.only {
        Some(only) => step.name == only,
        None => step.is_quick() || !config.quick,
    };
    for step in STEPS.iter().filter(selected) {
        let outcome = step.execute(config);
        let stop = step.is_blocking() && !outcome.passed;
        outcomes.push(outcome);
        if stop {
            break;
        }
    }
    outcomes
}

fn main() -> ExitCode {
    if let Some(code) = startup::measure_child() {
        return code;
    }
    let config = match Config::parse(std::env::args().skip(1)) {
        Ok(config) => config,
        Err(error) => {
            eprintln!("quench-gate: {error}");
            return ExitCode::from(USAGE_ERROR);
        }
    };
    let outcomes = run(&config);
    step::print(&outcomes);
    let all_passed = outcomes.iter().all(|outcome| outcome.passed);
    if all_passed {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
