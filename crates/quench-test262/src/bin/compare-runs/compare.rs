//! The comparison of the sequential, parallel and individual runs' outcomes.
use super::*;
use std::collections::HashMap;

/// One pair of runs, by index into `[individual, sequential, parallel]`, with the labels its
/// sampled differences and its summary line print under.
struct Pairing {
    sample: &'static str,
    summary: &'static str,
    left: usize,
    right: usize,
}

const PAIRINGS: [Pairing; 3] = [
    Pairing {
        sample: "IND vs SEQ",
        summary: "individual vs sequential",
        left: 0,
        right: 1,
    },
    Pairing {
        sample: "IND vs PAR",
        summary: "individual vs parallel",
        left: 0,
        right: 2,
    },
    Pairing {
        sample: "SEQ vs PAR",
        summary: "sequential vs parallel",
        left: 1,
        right: 2,
    },
];

/// The number of differing tests whose outcomes a report samples.
const SAMPLE_LIMIT: usize = 5;

pub(super) fn compare_outcomes(a: &Outcomes, b: &Outcomes, c: &Outcomes) -> String {
    let runs = [&a.per_test, &b.per_test, &c.per_test].map(|pairs| to_map(pairs));
    let mut keys: Vec<PathBuf> = runs.iter().flat_map(|run| run.keys()).cloned().collect();
    keys.sort();
    keys.dedup();
    let mut differing = [0usize; 3];
    let mut sample_lines: Vec<String> = Vec::new();
    for key in &keys {
        let outcomes = runs.each_ref().map(|run| run.get(key).cloned());
        for (count, pairing) in differing.iter_mut().zip(&PAIRINGS) {
            let (left, right) = (&outcomes[pairing.left], &outcomes[pairing.right]);
            if left != right {
                *count += 1;
                if sample_lines.len() < SAMPLE_LIMIT {
                    sample_lines.push(format!(
                        "{}: {} -> {left:?} vs {right:?}",
                        pairing.sample,
                        key.display()
                    ));
                }
            }
        }
    }
    divergence_report(a.per_test.len(), &differing, &sample_lines)
}

/// The report of the three runs over `compared` tests: that they agree, or how many tests differ
/// between each pair of runs with the sampled differences.
fn divergence_report(
    compared: usize,
    differing: &[usize; 3],
    sample_lines: &[String],
) -> String {
    if differing.iter().all(|&count| count == 0) {
        return format!(
            "OK: {compared} tests identical across individual, sequential, and parallel runs\n"
        );
    }
    let mut report = String::from("DIVERGED:\n");
    for (pairing, count) in PAIRINGS.iter().zip(differing) {
        report.push_str(&format!(
            "  {:<26}{count} differing tests\n",
            format!("{}:", pairing.summary)
        ));
    }
    for line in sample_lines {
        report.push_str(&format!("  {line}\n"));
    }
    report
}

fn to_map(pairs: &[(PathBuf, Verdict)]) -> HashMap<PathBuf, Verdict> {
    pairs.iter().cloned().collect()
}
