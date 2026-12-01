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
    let mut over_node = BTreeSet::new();
    let (mut broken, mut inversions, mut default_inversions, mut over_budget) =
        (0, BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
    let mut lines: Vec<(f64, String)> = Vec::new();
    for (name, &[interpreter, baseline, optimized]) in &counts {
        let c = rows.get(name).map_or(f64::NAN, |row| row.c);
        let fault = tier_fault_against(
            [interpreter, baseline, optimized],
            rows.get(name).map(|row| row.budget),
            node_jit.get(name).copied(),
        );
        if fault.default_over_node_jit {
            over_node.insert(name.clone());
        }
        if fault.b_jit_over_no_jit {
            inversions.insert(format!("{name} b-jit"));
        }
        if fault.default_over_b_jit {
            default_inversions.insert(format!("{name} default"));
        }
        if fault.default_over_budget {
            over_budget.insert(name.clone());
        }
        if fault.inverted() {
            broken += 1;
        }
        let labels = fault.labels().join(" ");
        lines.push((optimized / c.max(1.0), format!("{name:<16}{interpreter:>10.1}{baseline:>10.1}{optimized:>10.1}{c:>7.1}{:>7.1}x  {labels}", optimized / c.max(1.0))));
    }
    lines.sort_by(|a, b| b.0.total_cmp(&a.0));
    let head = format!(
        "{:<16}{:>10}{:>10}{:>10}{:>7}{:>8}  {}",
        "op", "no-jit", "b-jit", "default", "C", "d/C", "breaks"
    );
    let table = std::iter::once(head)
        .chain(lines.into_iter().map(|(_, line)| line))
        .collect::<Vec<_>>()
        .join("\n");
    let measured: BTreeSet<String> = counts.keys().cloned().collect();
    let write = debt_write(ops);
    let mut failures = hold_debt(config, TIER_INVERSIONS, &inversions, &measured, write)?;
    failures.extend(hold_debt(
        config,
        DEFAULT_INVERSIONS,
        &default_inversions,
        &measured,
        write,
    )?);
    failures.extend(hold_debt(
        config,
        DEFAULT_OVER,
        &over_budget,
        &measured,
        write,
    )?);
    failures.extend(hold_debt(
        config,
        DEFAULT_OVER_NODE,
        &over_node,
        &measured,
        write,
    )?);
    let default = counts
        .iter()
        .map(|(name, &[.., optimized])| (name.clone(), optimized))
        .collect();
    let (bound_failures, bound_report) = c_bound::hold(config, &c_counts(rows), &default, write)?;
    failures.extend(bound_failures);
    let report = format!(
        "tiers: {broken} of {} ops out of order, {} with default past its budget (C parity: max(C + 1, 1.25x C)), {} with default past Node JIT\n{table}\n\n{bound_report}",
        counts.len(),
        over_budget.len(),
        over_node.len()
    );
    Ok((failures, report))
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
