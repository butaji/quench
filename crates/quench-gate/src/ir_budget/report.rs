use super::*;

/// The report: every measured op, worst budget ratio first, with its three largest handlers.
pub(super) fn table(measured: &[Measured], rows: &BTreeMap<String, Row>) -> String {
    let mut lines: Vec<(f64, String)> = measured
        .iter()
        .filter_map(|(name, count, split, _)| {
            let row = rows.get(name)?;
            Some(table_line(name, *count, split, row))
        })
        .collect();
    lines.sort_by(|a, b| b.0.total_cmp(&a.0));
    let head = format!(
        "{:<16}{:>10}{:>8}{:>9}{:>7}{:>8}        {}",
        "op", "Ir/iter", "budget", "ceiling", "C", "vs C", "largest handlers"
    );
    std::iter::once(head)
        .chain(lines.into_iter().map(|(_, line)| line))
        .collect::<Vec<_>>()
        .join("\n")
}

/// One op's row of the report, with its ratio to its budget (the sort key) and its top handlers.
pub(super) fn table_line(
    name: &str,
    count: f64,
    split: &[(String, f64)],
    row: &Row,
) -> (f64, String) {
    let ceiling = row
        .ceiling
        .map_or_else(|| "-".to_owned(), |ceiling| format!("{ceiling:.1}"));
    let state = if count <= row.budget() + SAME_COUNT {
        "ok  "
    } else {
        "over"
    };
    let top: Vec<String> = split
        .iter()
        .take(TOP_HANDLERS)
        .map(|(handler, share)| format!("{share:.0} {handler}"))
        .collect();
    (
        count / row.budget(),
        format!(
            "{name:<16}{count:>10.1}{:>8.1}{ceiling:>9}{:>7.1}{:>7.1}x  {state}  {}",
            row.budget(),
            row.c,
            count / row.c.max(1.0),
            top.join(", ")
        ),
    )
}

/// The handlers ranked by their instructions per iteration summed over every measured op: what
/// one cut in one handler buys across the primitives.
pub(super) fn ranking(measured: &[Measured]) -> String {
    let mut totals: BTreeMap<&str, (f64, usize)> = BTreeMap::new();
    for (_, _, split, _) in measured {
        for (handler, share) in split {
            let entry = totals.entry(handler).or_default();
            entry.0 += share;
            entry.1 += 1;
        }
    }
    let mut ranked: Vec<_> = totals.into_iter().collect();
    ranked.sort_by(|a, b| b.1.0.total_cmp(&a.1.0));
    let lines = ranked
        .iter()
        .take(RANKED)
        .map(|(handler, (sum, ops))| format!("{sum:>8.1}{ops:>5}  {handler}"));
    std::iter::once(format!(
        "{:>8}{:>5}  handler (Ir/iter summed over ops, ops it runs in)",
        "Ir", "ops"
    ))
    .chain(lines)
    .collect::<Vec<_>>()
    .join("\n")
}

/// Name parts of the lane handlers that run only where a fast form missed: in steady state each
/// is waste (a site that never settles, a cache that never fills), whose budget is zero.
pub(super) const SLOW_PATHS: [&str; 6] =
    ["_miss", "_refresh", "_slow", "deopt", "bail", "_general"];

/// The slow-path handlers (`SLOW_PATHS`) each op runs in steady state, largest first.
pub(super) fn waste(measured: &[Measured]) -> String {
    let mut rows: Vec<(f64, String)> = measured
        .iter()
        .flat_map(|(op, _, split, _)| {
            split
                .iter()
                .filter(|(handler, share)| {
                    *share >= 1.0
                        && handler.starts_with("lane_")
                        && SLOW_PATHS.iter().any(|part| handler.contains(part))
                })
                .map(move |(handler, share)| (*share, format!("{share:>8.1}  {op:<16}{handler}")))
        })
        .collect();
    rows.sort_by(|a, b| b.0.total_cmp(&a.0));
    let head = format!(
        "{:>8}  {:<16}{}",
        "Ir", "op", "slow path run in steady state (zero budget)"
    );
    std::iter::once(head)
        .chain(rows.into_iter().map(|(_, row)| row))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The recorded split: op, handler, share, one per line.
pub(super) fn parse_splits(text: &str) -> BTreeMap<String, BTreeMap<String, f64>> {
    let mut splits: BTreeMap<String, BTreeMap<String, f64>> = BTreeMap::new();
    for line in text.lines().filter(|line| !line.starts_with('#')) {
        let mut fields = line.splitn(SPLIT_FIELDS, ' ');
        let (Some(op), Some(share), Some(handler)) = (
            fields.next(),
            fields.next().and_then(|share| share.parse().ok()),
            fields.next(),
        ) else {
            continue;
        };
        splits
            .entry(op.to_owned())
            .or_default()
            .insert(handler.to_owned(), share);
    }
    splits
}

pub(super) fn render_splits(splits: &BTreeMap<String, BTreeMap<String, f64>>) -> String {
    let mut text = String::from(
        "# Each op's Ir/iter split by handler (callgrind self cost), recorded by a passing `quench-gate --only ir-budget`.\n# op share handler; the gate names the handlers that grew against these. Not edited by hand.\n",
    );
    for (op, split) in splits {
        let mut shares: Vec<_> = split.iter().collect();
        shares.sort_by(|a, b| b.1.total_cmp(a.1).then_with(|| a.0.cmp(b.0)));
        for (handler, share) in shares {
            text.push_str(&format!("{op} {share:.1} {handler}\n"));
        }
    }
    text
}

/// The handlers of `split` that grew against `recorded`, as `handler +delta`.
pub(super) fn grown_handlers(split: &Split, recorded: Option<&BTreeMap<String, f64>>) -> String {
    let Some(recorded) = recorded else {
        return "no recorded split".to_owned();
    };
    let mut deltas: Vec<(String, f64)> = split
        .iter()
        .map(|(handler, share)| {
            (
                handler.clone(),
                share - recorded.get(handler).copied().unwrap_or(0.0),
            )
        })
        .collect();
    deltas.extend(
        recorded
            .iter()
            .filter(|(handler, _)| !split.iter().any(|(name, _)| name == *handler))
            .map(|(handler, share)| (handler.clone(), -share)),
    );
    deltas.retain(|(_, delta)| delta.abs() >= SHARE_FLOOR);
    deltas.sort_by(|a, b| b.1.total_cmp(&a.1));
    if deltas.is_empty() {
        return "no handler moved by a whole instruction".to_owned();
    }
    deltas
        .iter()
        .map(|(handler, delta)| format!("{delta:+.1} {handler}"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The handler of `split` that grew most against `recorded`, else its largest.
pub(super) fn most_grown(split: &Split, recorded: Option<&BTreeMap<String, f64>>) -> String {
    let grown = split.iter().map(|(handler, share)| {
        (
            handler,
            share
                - recorded
                    .and_then(|recorded| recorded.get(handler))
                    .copied()
                    .unwrap_or(0.0),
        )
    });
    grown
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map_or_else(String::new, |(handler, _)| handler.clone())
}

/// The report of a run: every measured op's budget row, the handler ranking, the slow paths.
pub(super) fn measured_report(measured: &[Measured], rows: &BTreeMap<String, Row>) -> String {
    format!(
        "{}\n\n{}\n\n{}",
        table(measured, rows),
        ranking(measured),
        waste(measured)
    )
}

/// The per-op budgets (`op_budget`) over the tiers measured (`[no-jit, b-jit, default]`, a tier not
/// run is empty): each tier's overruns held by its debt list, and the report.
pub(super) fn op_budgets(
    config: &Config,
    ops: &[String],
    runs: [&[Measured]; 3],
) -> Result<(Vec<String>, String), String> {
    let path = config.root.join(op_budget::BUDGETS);
    let text = fs::read_to_string(&path).map_err(|error| format!("{}: {error}", path.display()))?;
    let budgets = op_budget::parse(&text)?;
    let tier_runs = tiered_runs(runs);
    let tiers: Vec<(&str, &[op_budget::Run])> = tier_runs
        .iter()
        .map(|(tier, runs)| (*tier, runs.as_slice()))
        .collect();
    let (verdicts, report) = op_budget::judge(&tiers, &budgets);
    let mut failures = Vec::new();
    for (tier, list) in op_budget::OVER {
        let Some(verdict) = verdicts.get(tier) else {
            continue;
        };
        failures.extend(hold_debt(
            config,
            list,
            &verdict.over,
            &verdict.judged,
            debt_write(ops),
        )?);
    }
    Ok((failures, report))
}

/// The tiers that ran, each with its measured ops as the budget judge's runs.
pub(super) fn tiered_runs<'a>(
    runs: [&'a [Measured]; 3],
) -> Vec<(&'static str, Vec<op_budget::Run<'a>>)> {
    op_budget::OVER
        .iter()
        .zip(runs)
        .filter(|(_, run)| !run.is_empty())
        .map(|((tier, _), run)| {
            (
                *tier,
                run.iter()
                    .map(|(op, count, split, _)| op_budget::Run {
                        op,
                        count: *count,
                        split,
                    })
                    .collect(),
            )
        })
        .collect()
}
