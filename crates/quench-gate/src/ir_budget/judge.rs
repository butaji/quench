use super::*;

/// Judges one full run: the ratchet and floors, the tier verdicts when `tiered`, the interpreter
/// over-budget debt and the per-op budgets.
pub(super) fn judge_full(
    config: &Config,
    ops: &[String],
    tiered: bool,
    rows: &mut BTreeMap<String, Row>,
    recorded: &BTreeMap<String, BTreeMap<String, f64>>,
) -> Result<Judged, String> {
    let [measured, baseline, optimized] = measure_modes(config, ops, tiered)?;
    let runs = [
        measured.as_slice(),
        baseline.as_slice(),
        optimized.as_slice(),
    ];
    let (tier_failures, tier_report) = tier_verdicts(config, ops, tiered, rows, runs)?;
    let over_budget = over_budget_ops(&measured, rows);
    let mut grown = ratchet(config, &measured, rows, recorded, ops.is_empty());
    let jit = tiered.then_some([baseline.as_slice(), optimized.as_slice()]);
    let (floor_report, floor_grown, floors_before, floors) =
        c_floor(config, ops, &measured, jit, rows);
    let (budget_failures, op_report) = budget_verdicts(config, ops, runs, &over_budget)?;
    grown.extend(tier_failures);
    grown.extend(floor_grown);
    grown.extend(budget_failures);
    let report = judge_report(
        &measured,
        rows,
        &floor_report,
        tiered,
        &tier_report,
        &op_report,
    );
    Ok(Judged {
        over: over_budget.len(),
        measured,
        grown,
        report,
        floors_before,
        floors,
    })
}

/// The interpreter counts of `ops`, and their tier counts too when `tiered`.
fn measure_modes(
    config: &Config,
    ops: &[String],
    tiered: bool,
) -> Result<[Vec<Measured>; 3], String> {
    let measured = measure(config, INTERPRETER, ops)?;
    let (baseline, optimized) = if tiered {
        (
            measure(config, "--b-jit", ops)?,
            measure(config, DEFAULT, ops)?,
        )
    } else {
        (Vec::new(), Vec::new())
    };
    Ok([measured, baseline, optimized])
}

/// The tier failures and report, when the ops are measured under the tiers.
fn tier_verdicts(
    config: &Config,
    ops: &[String],
    tiered: bool,
    rows: &BTreeMap<String, Row>,
    runs: [&[Measured]; 3],
) -> Result<(Vec<String>, String), String> {
    if !tiered {
        return Ok((Vec::new(), String::new()));
    }
    tiers(config, ops, rows, runs)
}

/// The ops over their interpreter budget.
fn over_budget_ops(measured: &[Measured], rows: &BTreeMap<String, Row>) -> BTreeSet<String> {
    measured
        .iter()
        .filter(|(name, count, _, _)| {
            rows.get(name)
                .is_some_and(|row| *count > row.budget + SAME_COUNT)
        })
        .map(|(name, ..)| name.clone())
        .collect()
}

/// The interpreter over-budget debt and the per-op budget failures, with the op budget report.
fn budget_verdicts(
    config: &Config,
    ops: &[String],
    runs: [&[Measured]; 3],
    over_budget: &BTreeSet<String>,
) -> Result<(Vec<String>, String), String> {
    let [interpreter, baseline, optimized] = runs;
    let measured_names: BTreeSet<String> =
        interpreter.iter().map(|(name, ..)| name.clone()).collect();
    let mut failures = hold_debt(
        config,
        INTERPRETER_OVER,
        over_budget,
        &measured_names,
        debt_write(ops),
    )?;
    let (op_failures, op_report) = op_budgets(config, ops, [interpreter, baseline, optimized])?;
    failures.extend(op_failures);
    Ok((failures, op_report))
}

/// The judged report: the measured table and floors, the tier report when `tiered`, then the op budgets.
fn judge_report(
    measured: &[Measured],
    rows: &BTreeMap<String, Row>,
    floor_report: &str,
    tiered: bool,
    tier_report: &str,
    op_report: &str,
) -> String {
    let mut report = format!("{}\n\n{floor_report}", measured_report(measured, rows));
    if tiered {
        report = format!("{report}\n\n{tier_report}");
    }
    format!("{report}\n\n{op_report}")
}
