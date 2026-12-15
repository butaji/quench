//! The shrink-only debt lists of the ir-budget step: a fault a list does not hold fails the step,
//! and a listed entry that no longer faults fails it too, so the lists only shrink.

use super::*;

/// Whether this run shrinks the debt lists from its measurements instead of failing on them:
/// `QUENCH_DEBT_WRITE=1` on a full run (a subset would drop the entries of the ops it skipped).
pub(super) fn debt_mode(ops: &[String]) -> LedgerMode {
    if ops.is_empty() {
        crate::suite_budgets::debt_mode()
    } else {
        LedgerMode::Hold
    }
}

/// A debt list's entries: its lines past the header, whitespace-normalised (`op` or `op tier`).
fn debt_entries(text: &str) -> BTreeSet<String> {
    text.lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|entry| !entry.is_empty())
        .collect()
}

/// What holding a debt list to the faults measured now comes to: the failures, and the entries
/// the list keeps.
#[derive(Debug, PartialEq)]
pub(super) struct Debt {
    pub(super) failures: Vec<String>,
    pub(super) kept: BTreeSet<String>,
}

/// Holds a debt list (`listed`) to the `faults` measured now, among the `measured` ops. A fault
/// the list does not hold fails. A listed entry for a measured op that no longer faults fails
/// too, so the list only shrinks; a writing `mode` removes that entry instead. Nothing is added to
/// a list that has entries: a writing mode on an empty list seeds it with the faults.
pub(super) fn judge_debt(
    listed: &BTreeSet<String>,
    faults: &BTreeSet<String>,
    measured: &BTreeSet<String>,
    path: &str,
    mode: LedgerMode,
) -> Debt {
    let mode = mode.for_ledger(listed.is_empty());
    if mode == LedgerMode::Seed {
        return Debt {
            failures: Vec::new(),
            kept: faults.clone(),
        };
    }
    // An entry names its op first; an entry for an op this run did not measure is not judged.
    let stale = |entry: &String| {
        !faults.contains(entry) && measured.contains(entry.split(' ').next().unwrap_or_default())
    };
    let mut failures: Vec<String> = faults
        .difference(listed)
        .map(|fault| format!("{fault}: not listed in {path}"))
        .collect();
    let kept = if mode != LedgerMode::Hold {
        listed
            .iter()
            .filter(|&entry| !stale(entry))
            .cloned()
            .collect()
    } else {
        failures.extend(stale_failures(listed, path, &stale));
        listed.clone()
    };
    Debt { failures, kept }
}

/// A failure for each listed entry that no longer faults (`stale`), to remove from `path`.
fn stale_failures(
    listed: &BTreeSet<String>,
    path: &str,
    stale: &dyn Fn(&String) -> bool,
) -> Vec<String> {
    listed
        .iter()
        .filter(|&entry| stale(entry))
        .map(|entry| format!("{entry}: no longer faults; remove it from {path}"))
        .collect()
}

/// Holds the debt list at `path` to the faults measured now (see `judge_debt`). With `write`, the
/// list is rewritten only when it changes, and only by removing or seeding entries.
pub(super) fn hold_debt(
    config: &Config,
    path: &str,
    faults: &BTreeSet<String>,
    measured: &BTreeSet<String>,
    mode: LedgerMode,
) -> Result<Vec<String>, String> {
    let file = config.root.join(path);
    let before =
        fs::read_to_string(&file).map_err(|error| format!("{}: {error}", file.display()))?;
    let listed = debt_entries(&before);
    let debt = judge_debt(&listed, faults, measured, path, mode);
    if mode != LedgerMode::Hold && debt.kept != listed {
        let body: String = debt.kept.iter().map(|entry| format!("{entry}\n")).collect();
        fs::write(&file, format!("{}{body}", header(&before)))
            .map_err(|error| format!("{}: {error}", file.display()))?;
    }
    Ok(debt.failures)
}
