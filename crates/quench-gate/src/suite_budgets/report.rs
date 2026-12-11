use super::*;

/// Rewrites the debt file with `next` (under its header, or the suite's default for a new file)
/// when that changes its text `before`.
pub(super) fn write_debt_file(
    path: &std::path::Path,
    before: &str,
    suite: &Suite,
    next: &Debt,
) -> Result<(), String> {
    let head = if before.is_empty() {
        suite.default_header()
    } else {
        header(before)
    };
    let text = render_debt(&head, next);
    if text != before {
        fs::write(path, &text).map_err(|error| format!("{}: {error}", path.display()))?;
    }
    Ok(())
}

/// Worst first: failures, then listed misses, then rows without a peer, then ok; within a rank,
/// the lowest score ratio first.
pub(super) fn sort_worst_first(rows: &mut [Row]) {
    let worst = |row: &Row| row.score_ratio.unwrap_or(f64::NEG_INFINITY);
    rows.sort_by(|a, b| {
        a.rank
            .cmp(&b.rank)
            .then_with(|| worst(a).total_cmp(&worst(b)))
    });
}

/// The entries of the debt list this sweep did not measure: they are stale, and the list must drop them.
pub(super) fn stale(debt: &Debt, scores: &Scores, ir: &IrCounts, debt_file: &str) -> Vec<String> {
    let mut failures = Vec::new();
    for (bench, mode, metric) in debt.misses.keys() {
        if !scores.contains_key(&(mode.clone(), bench.clone())) {
            failures.push(format!(
                "{bench} {mode} {}: not measured in this sweep; remove it from {debt_file}",
                metric.name()
            ));
        }
    }
    for bench in debt.ceilings.keys() {
        if !ir.contains_key(bench) {
            failures.push(format!(
                "ir {bench}: not measured in this sweep; remove it from {debt_file}"
            ));
        }
    }
    failures
}

pub(super) fn ratio(value: Option<f64>) -> String {
    value.map_or_else(|| "-".to_owned(), |ratio| format!("{ratio:.2}x"))
}

pub(super) fn table(rows: &[Row]) -> String {
    let head = format!(
        "{:<18}{:<11}{:>9}  {:<18}{:>9}{:>9}{:>13}  {}",
        "bench", "mode", "quench", "best peer", "score x", "rss x", "ir", "verdict"
    );
    let lines = rows.iter().map(|row| {
        let score = row
            .score
            .map_or_else(|| FAIL.to_owned(), |score| score.to_string());
        let peer = row.best_peer.map_or_else(
            || "-".to_owned(),
            |(engine, score)| format!("{engine} {score}"),
        );
        let ir = row
            .ir
            .map_or_else(|| "-".to_owned(), |ir| format!("{ir:.0}"));
        format!(
            "{:<18}{:<11}{:>9}  {:<18}{:>9}{:>9}{:>13}  {}",
            row.bench,
            row.mode,
            score,
            peer,
            ratio(row.score_ratio),
            ratio(row.rss_ratio),
            ir,
            row.verdict
        )
    });
    std::iter::once(head)
        .chain(lines)
        .collect::<Vec<_>>()
        .join("\n")
}

pub(super) fn read(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))
}

/// The sweep and comparator paths from their variables; both must be set.
pub(super) fn inputs(
    suite: &Suite,
    sweep: Option<OsString>,
    comparators: Option<OsString>,
) -> Result<(PathBuf, PathBuf), String> {
    match (sweep, comparators) {
        (Some(sweep), Some(comparators)) => Ok((PathBuf::from(sweep), PathBuf::from(comparators))),
        _ => Err(format!(
            "{} needs a finished sweep: set {} and {}\nto leave the step out, run with --quick or --only <other step>",
            suite.step, suite.sweep_variable, suite.comparators_variable
        )),
    }
}

/// The verdict of a judgement: its failures first, then the summary and the table.
pub(super) fn verdict_of(suite: &Suite, judgement: &Judgement, table: &str, note: &str) -> Verdict {
    let summary = format!(
        "{note}: {} rows, {} failures (debt list {})",
        judgement.rows.len(),
        judgement.failures.len(),
        suite.debt
    );
    if judgement.failures.is_empty() {
        return Ok(format!("{summary}\n{table}"));
    }
    Err(format!(
        "{}\n\n{summary}\n{table}",
        judgement.failures.join("\n")
    ))
}

/// The `js3-budgets` step.
pub fn run_js3(config: &Config) -> Verdict {
    run(config, &JS3)
}
