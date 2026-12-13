use super::*;

/// A diagnostic run of one mode (`b-jit`, `u-jit` or `default`): its ops over budget, measured
/// against the budgets without touching the ceilings.
pub(super) fn single_mode(
    config: &Config,
    mode: &str,
    ops: &[String],
    rows: &BTreeMap<String, Row>,
) -> Verdict {
    let flag = if mode == DEFAULT_MODE {
        DEFAULT_MODE.to_owned()
    } else {
        format!("--{mode}")
    };
    let measured = measure(config, &flag, ops)?;
    let over = measured
        .iter()
        .filter(|(name, count, _, _)| {
            rows.get(name)
                .is_some_and(|row| *count > row.budget() + SAME_COUNT)
        })
        .count();
    Ok(format!(
        "{mode}: {over} of {} ops over budget (ceilings hold for --no-jit only)\n{}",
        measured.len(),
        measured_report(&measured, rows)
    ))
}

/// The ops `QUENCH_IR_BUDGET_OPS` names, comma-separated (empty ones skipped).
pub(super) fn ops_from_env() -> Vec<String> {
    env::var(OPS_VARIABLE)
        .unwrap_or_default()
        .split(',')
        .filter(|op| !op.is_empty())
        .map(str::to_owned)
        .collect()
}

/// The verdict of a mode other than the tiered run (`no-jit` and `tiers` return `None`), or
/// the error for a mode the step does not know.
pub(super) fn other_mode(
    config: &Config,
    mode: &str,
    ops: &[String],
    rows: &BTreeMap<String, Row>,
) -> Option<Verdict> {
    match mode {
        TIERS | "no-jit" => None,
        "b-jit" | "u-jit" | DEFAULT_MODE => Some(single_mode(config, mode, ops, rows)),
        other => Some(Err(format!(
            "{MODE_VARIABLE}={other}: expected tiers (the default), no-jit, b-jit, default or u-jit"
        ))),
    }
}

/// Rewrites the budget file with `rows` when they differ from its text `before`.
pub(super) fn write_budget_file(
    path: &std::path::Path,
    before: &str,
    rows: &BTreeMap<String, Row>,
) -> Result<(), String> {
    let after = render(&header(before), rows);
    if after != before {
        fs::write(path, &after).map_err(|error| format!("{}: {error}", path.display()))?;
    }
    Ok(())
}

/// The report of a run over a subset of ops (their ceilings and split are not recorded).
pub(super) fn subset_summary(count: usize, over: usize, report: &str) -> String {
    format!(
        "{} ops within their Ir ceilings; {over} over budget (a subset: ceilings and the split are recorded by a run of every op)\n{report}",
        count
    )
}

/// Records each measured op's handler split and rewrites the handlers file when it changed.
pub(super) fn record_handlers(
    path: &std::path::Path,
    before: &str,
    recorded: &mut BTreeMap<String, BTreeMap<String, f64>>,
    measured: &[Measured],
) -> Result<(), String> {
    for (name, _, split, _) in measured {
        recorded.insert(name.clone(), split.iter().cloned().collect());
    }
    let after = render_splits(recorded);
    if after != before {
        fs::write(path, &after).map_err(|error| format!("{}: {error}", path.display()))?;
    }
    Ok(())
}
