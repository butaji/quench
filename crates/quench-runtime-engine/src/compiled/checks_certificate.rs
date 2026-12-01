//! The hot-path checks certificate (`QUENCH_TRACE=jones`), purity's second count beside the row
//! share: each compiled body or region reports the run-time checks its code keeps, the places a
//! failed check leaves it. Its target is zero, every fact proved once at the edge and trusted in the
//! core; `tools/ir-gate.sh` sums the reports over the fixtures and the V8 v7 benches as "checks
//! total", which only shrinks.

use super::{ExitTable, exit_protocol::ExitFact};

/// The checks of a u-jit region: each exit site of its code, by the fact that site guards.
pub(crate) fn u_jit(function: u32, exits: &ExitTable) {
    if !quench_runtime::trace::Channel::Jones.on() {
        return;
    }
    let mut facts = std::collections::BTreeMap::<&str, usize>::new();
    for site in &exits.sites {
        *facts
            .entry(ExitFact::NAMES[site.fact as usize])
            .or_default() += 1;
    }
    report("u-jit", function, &facts);
}

/// The checks of a b-jit body or loop region: each exit edge of its entry and body rows, the branches a
/// failed guard takes out of the stitched code (`base_region::link`).
pub(crate) fn b_jit(function: u32, region: bool, edges: impl Iterator<Item = usize>) {
    if !quench_runtime::trace::Channel::Jones.on() {
        return;
    }
    let kind = if region {
        "row-exit-region"
    } else {
        "row-exit"
    };
    report(
        "b-jit",
        function,
        &std::collections::BTreeMap::from([(kind, edges.sum())]),
    );
}

fn report(tier: &str, function: u32, facts: &std::collections::BTreeMap<&str, usize>) {
    let checks: usize = facts.values().sum();
    let named: Vec<String> = facts
        .iter()
        .filter(|(_, n)| **n > 0)
        .map(|(fact, n)| format!("{fact}:{n}"))
        .collect();
    eprintln!(
        "QUENCH_CHECKS tier={tier} function={function} checks={checks} facts=[{}]",
        named.join(",")
    );
}
