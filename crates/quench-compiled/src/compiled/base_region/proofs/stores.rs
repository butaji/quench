//! Store admission: the rows whose stores test a proven store admits, and the rechecks of the stores word.

use super::*;

/// Whether `row`, reached with `held`, is a store the inline-cache known-set row takes: its receiver `held` proves a direct
/// object, and it names no second register and is not declined (so no step runs in its place).
pub(super) fn admitted_store(row: &Decoded, held: &Proved) -> bool {
    matches!(row.heap, Some(Heap::SiteStore))
        && row.also.is_none()
        && row.declined.is_none()
        && receiver(row).is_some_and(|register| held.holds(register))
}

/// Whether `row`, reached with `held`, re-reads the stores word before it stores (`Decoded::recheck`): an admitted store
/// whose flag a call cleared.
pub(super) fn recheck_store(row: &Decoded, held: &Proved) -> bool {
    !held.stores && held.released && admitted_store(row, held)
}

/// The rows of `from`'s successors that are rows of the region.
pub(super) fn next_rows(rows: &[Decoded], span: &Span, from: usize) -> Vec<usize> {
    rows[from]
        .successors(from, rows.len(), span)
        .filter_map(|next| match next {
            Next::Row(k) => Some(k),
            Next::Leave(_) => None,
        })
        .collect()
}

/// Whether a proven store follows `from` before the next row that may rewrite the stores word: the re-read at `from`
/// then admits it too, so the re-read is worth its test.
pub(super) fn admits_after(rows: &[Decoded], span: &Span, before: &[Option<Proved>], from: usize) -> bool {
    let mut seen = BitSet::default();
    let mut pending = next_rows(rows, span, from);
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
            pending.extend(next_rows(rows, span, k));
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

