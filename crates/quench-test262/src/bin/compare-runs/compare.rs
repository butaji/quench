//! The comparison of the sequential, parallel and individual runs' outcomes.
use super::*;
use std::collections::HashMap;

pub(super) fn compare_outcomes(a: &Outcomes, b: &Outcomes, c: &Outcomes) -> String {
    let map_a = to_map(&a.per_test);
    let map_b = to_map(&b.per_test);
    let map_c = to_map(&c.per_test);
    let mut keys: Vec<PathBuf> = map_a
        .keys()
        .chain(map_b.keys())
        .chain(map_c.keys())
        .cloned()
        .collect();
    keys.sort();
    keys.dedup();
    let mut ind_seq = 0usize;
    let mut ind_par = 0usize;
    let mut seq_par = 0usize;
    let mut sample_lines: Vec<String> = Vec::new();
    for key in &keys {
        let oa = map_a.get(key).cloned();
        let ob = map_b.get(key).cloned();
        let oc = map_c.get(key).cloned();
        ind_seq += individual_vs_sequential(key, &oa, &ob, &mut sample_lines);
        ind_par += individual_vs_parallel(key, &oa, &oc, &mut sample_lines);
        seq_par += sequential_vs_parallel(key, &ob, &oc, &mut sample_lines);
    }
    divergence_report(a.per_test.len(), (ind_seq, ind_par, seq_par), &sample_lines)
}

/// Counts one test whose individual and sequential outcomes differ, sampling the first few such
/// differences; returns 1 when the outcomes differ, else 0.
fn individual_vs_sequential(
    key: &Path,
    oa: &Option<TestOutcome>,
    ob: &Option<TestOutcome>,
    sample_lines: &mut Vec<String>,
) -> usize {
    if oa == ob {
        return 0;
    }
    if sample_lines.len() < 5 {
        sample_lines.push(format!(
            "IND vs SEQ: {} -> {:?} vs {:?}",
            key.display(),
            oa,
            ob
        ));
    }
    1
}

/// Counts one test whose individual and parallel outcomes differ, sampling the first few such
/// differences; returns 1 when the outcomes differ, else 0.
fn individual_vs_parallel(
    key: &Path,
    oa: &Option<TestOutcome>,
    oc: &Option<TestOutcome>,
    sample_lines: &mut Vec<String>,
) -> usize {
    if oa == oc {
        return 0;
    }
    if sample_lines.len() < 5 {
        sample_lines.push(format!(
            "IND vs PAR: {} -> {:?} vs {:?}",
            key.display(),
            oa,
            oc
        ));
    }
    1
}

/// Counts one test whose sequential and parallel outcomes differ, sampling the first few such
/// differences; returns 1 when the outcomes differ, else 0.
fn sequential_vs_parallel(
    key: &Path,
    ob: &Option<TestOutcome>,
    oc: &Option<TestOutcome>,
    sample_lines: &mut Vec<String>,
) -> usize {
    if ob == oc {
        return 0;
    }
    if sample_lines.len() < 5 {
        sample_lines.push(format!(
            "SEQ vs PAR: {} -> {:?} vs {:?}",
            key.display(),
            ob,
            oc
        ));
    }
    1
}

/// The report of the three runs over `compared` tests: that they agree, or how many tests differ
/// between each pair of runs with the sampled differences.
fn divergence_report(
    compared: usize,
    (ind_seq, ind_par, seq_par): (usize, usize, usize),
    sample_lines: &[String],
) -> String {
    let mut report = String::new();
    if ind_seq == 0 && ind_par == 0 && seq_par == 0 {
        report.push_str(&format!(
            "OK: {} tests identical across individual, sequential, and parallel runs\n",
            compared
        ));
    } else {
        report.push_str("DIVERGED:\n");
        report.push_str(&format!(
            "  individual vs sequential: {ind_seq} differing tests\n"
        ));
        report.push_str(&format!(
            "  individual vs parallel:   {ind_par} differing tests\n"
        ));
        report.push_str(&format!(
            "  sequential vs parallel:   {seq_par} differing tests\n"
        ));
        for line in sample_lines {
            report.push_str(&format!("  {line}\n"));
        }
    }
    report
}

fn to_map(pairs: &[(PathBuf, TestOutcome)]) -> HashMap<PathBuf, TestOutcome> {
    pairs.iter().cloned().collect()
}
