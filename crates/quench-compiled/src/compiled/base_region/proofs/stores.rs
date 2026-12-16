//! Store admission: the rows whose stores test a proven store admits, and the rechecks of the stores word.

use super::*;

/// Whether `row`, reached with `held`, is a store the inline-cache known-set row takes: its receiver `held` proves a direct
/// object, and it names no second register and is not declined (so no step runs in its place).
pub(super) fn admitted_store(row: &Decoded, held: &Proved) -> bool {
    matches!(row.heap, Some(Heap::SiteStore))
        && !row.writes_also()
        && row.declined.is_none()
        && receiver(row).is_some_and(|register| held.holds(register))
}

/// Whether `row`, reached with `held`, re-reads the stores word before it stores (`Decoded::recheck`): an admitted store
/// whose flag a call cleared.
pub(super) fn recheck_store(row: &Decoded, held: &Proved) -> bool {
    !held.stores && held.released && admitted_store(row, held)
}

/// Whether a proven store follows `from` before the next row that may rewrite the stores word: the re-read at `from`
/// then admits it too, so the re-read is worth its test.
pub(super) fn admits_after(rows: &[Decoded], span: &Span, before: &[Option<Proved>], from: usize) -> bool {
    let mut seen = BitSet::default();
    let mut pending: Vec<usize> = rows[from].row_successors(from, rows.len(), span).collect();
    while let Some(k) = pending.pop() {
        if seen.contains(k) {
            continue;
        }
        seen.insert_growing(k);
        let Some(held) = before[k].as_ref() else {
            continue;
        };
        if admitted_store(&rows[k], held) {
            return true;
        }
        if !clears_stores(&rows[k]) {
            pending.extend(rows[k].row_successors(k, rows.len(), span));
        }
    }
    false
}

/// The rows that re-read the stores word before they store (`Decoded::recheck`): each store `recheck_store` takes, where
/// a proven store follows it before the next kill (`admits_after`). Other rows are false.
pub(super) fn rechecks(rows: &[Decoded], span: &Span, before: &[Option<Proved>]) -> BitSet {
    BitSet::from_fn(rows.len(), |k| {
        before[k]
            .as_ref()
            .is_some_and(|held| recheck_store(&rows[k], held))
            && admits_after(rows, span, before, k)
    })
}

