//! The interpreter as the oracle. Every tier is a projection of the interpreter, so for every program and input each tier
//! must observe what the interpreter observes: its output (the effects, in order), its return value and its thrown
//! error. `differ` names the tiers that do not agree; `shrink` reduces a disagreement to a minimal program.

use crate::Tier;
use core::ops::Range;

/// What a run shows: the output it printed (its effects, in order) and how it ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Observation {
    pub output: String,
    pub outcome: Outcome,
}

/// How a run ended: the value it returned, the error it threw, or the compile refusal that kept it from running.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Returned(String),
    Threw(String),
    /// The AOT compiler refused the program, with its reason. The Jones census counts refusals, so `differ` does not
    /// report them as wrong answers.
    Refused(String),
}

/// A program's text and the extension its file carries (`js`, `cjs`, `lua`), which selects how a tier loads it.
#[derive(Clone, Copy, Debug)]
pub struct Source<'a> {
    pub text: &'a str,
    pub extension: &'a str,
}

/// A run of a program under one tier. The interpreter is the oracle; every other tier is compared against it.
pub trait Run {
    /// The projection of the staged rows this run is.
    const TIER: Tier;
    /// Runs `source` and observes it.
    fn run(&self, source: Source<'_>) -> Observation;
}

/// The dyn-compatible face of `Run`, so tiers of different types can share one list.
pub trait RunDyn {
    /// The tier this run is.
    fn tier(&self) -> Tier;
    /// Runs `source` and observes it.
    fn run_dyn(&self, source: Source<'_>) -> Observation;
}

impl<R: Run> RunDyn for R {
    fn tier(&self) -> Tier {
        R::TIER
    }
    fn run_dyn(&self, source: Source<'_>) -> Observation {
        self.run(source)
    }
}

/// The tiers whose observation of `source` differs from the oracle's, each with what it observed. A decline is no
/// difference (see `declined`).
pub fn differ<I: Run>(oracle: &I, tiers: &[&dyn RunDyn], source: Source<'_>) -> Vec<(Tier, Observation)> {
    let expected = oracle.run(source);
    tiers
        .iter()
        .filter_map(|run| {
            let actual = run.run_dyn(source);
            (actual != expected && !declined(run.tier(), &actual)).then(|| (run.tier(), actual))
        })
        .collect()
}

/// A decline is agreement only for AOT and the default mode: they may refuse a program, and the Jones census counts
/// those refusals. A refusal ran nothing, so it must carry no output; any other observation is a disagreement.
fn declined(tier: Tier, actual: &Observation) -> bool {
    matches!(tier, Tier::Aot | Tier::Default)
        && matches!(actual.outcome, Outcome::Refused(_))
        && actual.output.is_empty()
}

/// A program is cut into at least this many pieces, and each round cuts the pieces twice as fine.
const SPLIT: usize = 2;

/// A minimal program, by delta debugging (ddmin) over its lines, that still satisfies `still_differs`. A program the
/// predicate does not hold of is returned unchanged.
pub fn shrink(program: &str, still_differs: impl Fn(&str) -> bool) -> String {
    if !still_differs(program) {
        return program.to_owned();
    }
    let mut lines: Vec<&str> = program.lines().collect();
    let mut granularity = SPLIT;
    while lines.len() >= SPLIT {
        match reducible(&lines, granularity, &still_differs) {
            Some(smaller) => {
                lines = smaller;
                granularity = (granularity - 1).max(SPLIT);
            }
            None if granularity >= lines.len() => break,
            None => granularity = (granularity * SPLIT).min(lines.len()),
        }
    }
    lines.join("\n")
}

/// The first piece of `lines`, cut into `granularity` pieces, or the rest of it without that piece, that still differs.
fn reducible<'a>(
    lines: &[&'a str],
    granularity: usize,
    still_differs: &impl Fn(&str) -> bool,
) -> Option<Vec<&'a str>> {
    let size = lines.len().div_ceil(granularity);
    (0..lines.len())
        .step_by(size)
        .map(|start| start..(start + size).min(lines.len()))
        .flat_map(|range| [piece(lines, &range), rest(lines, &range)])
        .find(|candidate| !candidate.is_empty() && still_differs(&candidate.join("\n")))
}

fn piece<'a>(lines: &[&'a str], range: &Range<usize>) -> Vec<&'a str> {
    lines[range.clone()].to_vec()
}

fn rest<'a>(lines: &[&'a str], range: &Range<usize>) -> Vec<&'a str> {
    [&lines[..range.start], &lines[range.end..]].concat()
}
