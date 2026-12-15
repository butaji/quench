//! A gate step and the outcome the summary table shows.

use std::time::{Duration, Instant};

use crate::config::Config;

/// A step passes with a one-line detail, or fails with the report of what broke.
pub type Verdict = Result<String, String>;

/// Which steps `--quick` runs, and which failure stops the run: a quick step always runs, a blocking
/// step is one whose failure leaves the steps after it without anything to run on.
#[derive(Clone, Copy)]
pub enum Lane {
    Quick,
    Full,
    Blocking,
}

pub struct Step {
    pub name: &'static str,
    pub lane: Lane,
    pub run: fn(&Config) -> Verdict,
}

pub struct Outcome {
    pub name: &'static str,
    pub passed: bool,
    pub detail: String,
    pub elapsed: Duration,
}

impl Step {
    /// Whether `--quick` runs it.
    pub fn is_quick(&self) -> bool {
        matches!(self.lane, Lane::Quick)
    }

    /// Whether a failure leaves the steps after it without anything to run on.
    pub fn is_blocking(&self) -> bool {
        matches!(self.lane, Lane::Blocking)
    }

    pub fn execute(&self, config: &Config) -> Outcome {
        let started = Instant::now();
        let verdict = (self.run)(config);
        let elapsed = started.elapsed();
        let passed = verdict.is_ok();
        let (Ok(detail) | Err(detail)) = verdict;
        Outcome {
            name: self.name,
            passed,
            detail,
            elapsed,
        }
    }
}

/// The summary table, then the report of every failed step.
pub fn print(outcomes: &[Outcome]) {
    println!("{:<14}{:<7}{:>8}  detail", "step", "result", "seconds");
    for outcome in outcomes {
        let result = if outcome.passed { "ok" } else { "FAIL" };
        let first = outcome.detail.lines().next().unwrap_or_default();
        println!(
            "{:<14}{:<7}{:>8.1}  {first}",
            outcome.name,
            result,
            outcome.elapsed.as_secs_f64()
        );
    }
    for outcome in outcomes
        .iter()
        .filter(|outcome| !outcome.passed || outcome.detail.contains('\n'))
    {
        println!("\n--- {} ---\n{}", outcome.name, outcome.detail);
    }
}
