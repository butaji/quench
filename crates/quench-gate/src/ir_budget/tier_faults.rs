//! The tier verdict of the ir-budget step: each op's counts under the three tiers, the faults they
//! show (a tier costing more than the one below it, the default past its budget or Node JIT), and
//! the debt lists that hold them.

use super::*;

/// Each op's counts under the three tiers, `[no-jit, b-jit, default]`, from the three runs. An op
/// a run did not measure is NaN in that tier.
pub(super) fn tier_counts(runs: [&[Measured]; 3]) -> BTreeMap<String, [f64; 3]> {
    let mut counts: BTreeMap<String, [f64; 3]> = BTreeMap::new();
    for (index, run) in runs.into_iter().enumerate() {
        for (name, count, _, _) in run {
            counts.entry(name.clone()).or_insert([f64::NAN; TIER_COUNT])[index] = *count;
        }
    }
    counts
}

/// The faults one op's counts show: a tier that costs more than the tier below it, beyond the
/// same-count tolerance, and the default mode past its budget or Node JIT.
#[derive(Debug, Default, PartialEq)]
pub(super) struct TierFault {
    pub(super) b_jit_over_no_jit: bool,
    pub(super) default_over_b_jit: bool,
    pub(super) default_over_budget: bool,
    pub(super) default_over_node_jit: bool,
}

impl TierFault {
    pub(super) fn inverted(&self) -> bool {
        self.b_jit_over_no_jit || self.default_over_b_jit
    }

    pub(super) fn labels(&self) -> Vec<&'static str> {
        [
            (self.b_jit_over_no_jit, "b-jit>no-jit"),
            (self.default_over_b_jit, "default>b-jit"),
            (self.default_over_budget, "default>budget"),
            (self.default_over_node_jit, "default>node-jit"),
        ]
        .into_iter()
        .filter(|(on, _)| *on)
        .map(|(_, label)| label)
        .collect()
    }
}

/// One op's fault, from its counts `[no-jit, b-jit, default]` and its budget (C parity: max(C + 1, 1.25x C)) if it has one.
#[cfg(test)]
pub(super) fn tier_fault(
    [interpreter, baseline, optimized]: [f64; 3],
    budget: Option<f64>,
) -> TierFault {
    tier_fault_against([interpreter, baseline, optimized], budget, None)
}

/// `tier_fault`, with Node JIT's count for the op (`node_jit.txt`) where it has one.
pub(super) fn tier_fault_against(
    [interpreter, baseline, optimized]: [f64; 3],
    budget: Option<f64>,
    node_jit: Option<f64>,
) -> TierFault {
    TierFault {
        b_jit_over_no_jit: baseline > interpreter + tolerance(interpreter),
        default_over_b_jit: optimized > baseline + tolerance(baseline),
        // The design target: the default mode within the op's budget.
        default_over_budget: budget.is_some_and(|budget| optimized > budget + SAME_COUNT),
        // The competitive bar: the default mode no costlier than Node's optimizing JIT on the op.
        default_over_node_jit: node_jit.is_some_and(|node| optimized > node + tolerance(node)),
    }
}

/// The tier verdict over the three runs (`[no-jit, b-jit, default]`): the faults its debt lists do
/// not hold, and the report, each op's counts with the faults it breaks, worst default-to-C first.
pub(super) fn tiers(
    config: &Config,
    ops: &[String],
    rows: &BTreeMap<String, Row>,
    runs: [&[Measured]; 3],
) -> Result<(Vec<String>, String), String> {
    let counts = tier_counts(runs);
    let node_jit = node_jit_counts(config);
    let faults = tier_faults(&counts, rows, &node_jit);
    let measured: BTreeSet<String> = counts.keys().cloned().collect();
    let mut failures = tier_debt(config, ops, &measured, &faults)?;
    let default = counts
        .iter()
        .map(|(name, &[.., optimized])| (name.clone(), optimized))
        .collect();
    let (bound_failures, bound_report) =
        c_bound::hold(config, &c_counts(rows), &default, debt_write(ops))?;
    failures.extend(bound_failures);
    let broken = faults.iter().filter(|(_, fault)| fault.inverted()).count();
    let over_budget = faults
        .iter()
        .filter(|(_, fault)| fault.default_over_budget)
        .count();
    let over_node = faults
        .iter()
        .filter(|(_, fault)| fault.default_over_node_jit)
        .count();
    let table = tier_table(&counts, rows, &faults);
    let report = format!(
        "tiers: {broken} of {} ops out of order, {} with default past its budget (C parity: max(C + 1, 1.25x C)), {} with default past Node JIT\n{table}\n\n{bound_report}",
        counts.len(),
        over_budget,
        over_node
    );
    Ok((failures, report))
}

/// Each op's tier fault, from its three counts, its budget and Node JIT's count.
fn tier_faults<'a>(
    counts: &'a BTreeMap<String, [f64; 3]>,
    rows: &BTreeMap<String, Row>,
    node_jit: &BTreeMap<String, f64>,
) -> Vec<(&'a String, TierFault)> {
    counts
        .iter()
        .map(|(name, &[interpreter, baseline, optimized])| {
            let fault = tier_fault_against(
                [interpreter, baseline, optimized],
                rows.get(name).map(|row| row.budget()),
                node_jit.get(name).copied(),
            );
            (name, fault)
        })
        .collect()
}

/// The debt the tier faults must hold: inversions, default inversions, default over budget and
/// default over Node JIT.
fn tier_debt(
    config: &Config,
    ops: &[String],
    measured: &BTreeSet<String>,
    faults: &[(&String, TierFault)],
) -> Result<Vec<String>, String> {
    let write = debt_write(ops);
    let inversions = fault_set(faults, |fault| fault.b_jit_over_no_jit, b_jit_key);
    let default_inversions = fault_set(faults, |fault| fault.default_over_b_jit, default_key);
    let over_budget = fault_set(faults, |fault| fault.default_over_budget, same_key);
    let over_node = fault_set(faults, |fault| fault.default_over_node_jit, same_key);
    let mut failures = hold_debt(config, TIER_INVERSIONS, &inversions, measured, write)?;
    failures.extend(hold_debt(
        config,
        DEFAULT_INVERSIONS,
        &default_inversions,
        measured,
        write,
    )?);
    failures.extend(hold_debt(
        config,
        DEFAULT_OVER,
        &over_budget,
        measured,
        write,
    )?);
    failures.extend(hold_debt(
        config,
        DEFAULT_OVER_NODE,
        &over_node,
        measured,
        write,
    )?);
    Ok(failures)
}

/// The debt key of an op's b-jit inversion.
fn b_jit_key(name: &String) -> String {
    format!("{name} b-jit")
}

/// The debt key of an op's default inversion.
fn default_key(name: &String) -> String {
    format!("{name} default")
}

/// The debt key of an op, as it is.
fn same_key(name: &String) -> String {
    name.to_owned()
}

/// The keys of the ops whose fault `has` holds, made by `key`.
fn fault_set(
    faults: &[(&String, TierFault)],
    has: fn(&TierFault) -> bool,
    key: fn(&String) -> String,
) -> BTreeSet<String> {
    faults
        .iter()
        .filter(|(_, fault)| has(fault))
        .map(|(name, _)| key(name))
        .collect()
}

/// The per-op table, worst default-to-C first, under its header.
fn tier_table(
    counts: &BTreeMap<String, [f64; 3]>,
    rows: &BTreeMap<String, Row>,
    faults: &[(&String, TierFault)],
) -> String {
    let mut lines: Vec<(f64, String)> = counts
        .iter()
        .zip(faults)
        .map(|((name, &[interpreter, baseline, optimized]), (_, fault))| {
            let c = rows.get(name).map_or(f64::NAN, |row| row.c);
            let labels = fault.labels().join(" ");
            (optimized / c.max(1.0), format!("{name:<16}{interpreter:>10.1}{baseline:>10.1}{optimized:>10.1}{c:>7.1}{:>7.1}x  {labels}", optimized / c.max(1.0)))
        })
        .collect();
    lines.sort_by(|a, b| b.0.total_cmp(&a.0));
    let head = format!(
        "{:<16}{:>10}{:>10}{:>10}{:>7}{:>8}  {}",
        "op", "no-jit", "b-jit", "default", "C", "d/C", "breaks"
    );
    std::iter::once(head)
        .chain(lines.into_iter().map(|(_, line)| line))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Node JIT's count per op (`NODE_JIT`); empty where the file is missing.
fn node_jit_counts(config: &Config) -> BTreeMap<String, f64> {
    let text = fs::read_to_string(config.root.join(NODE_JIT)).unwrap_or_default();
    text.lines()
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            Some((fields.next()?.to_owned(), fields.next()?.parse().ok()?))
        })
        .collect()
}
