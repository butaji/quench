//! The reader records of the watched subjects: what read each subject, and what a change to it
//! retires. One record per subject, so a retirement reads one record rather than one list per
//! kind of reader (`Table::drain`).
use super::*;

/// The length past which a subject's cell list drops the cells already retired, at each power
/// of two, amortized over the pushes that grew it (`Dependencies::chain_cell`).
const CELL_READERS_PRUNE: usize = 8;

/// The byte size of a subject's record: a bitset word, padding, three `Vec` headers. Pinned so a
/// new column that grows the per-subject cost is a visible decision.
const SUBJECT_READERS_BYTES: usize = 80;
const _: () = assert!(std::mem::size_of::<SubjectReaders>() == SUBJECT_READERS_BYTES);

/// What read one watched subject, by kind of reader. Each column keeps its cheapest encoding:
/// proof kinds as a bitset (idempotent, so it cannot grow), inherited and fact entries as 4-byte
/// indexes, and chain cells as their 16-byte handles.
#[derive(Default)]
pub(super) struct SubjectReaders {
    /// The kinds of the proofs that read this subject, as bits (`ProofKind`).
    pub(super) proofs: u32,
    /// The inherited field cache entries whose chain proof read this subject.
    pub(super) inherited: Vec<u32>,
    /// The fact-table entries (`FactStore`) whose answer read this subject.
    pub(super) facts: Vec<u32>,
    /// The chain cells whose chain holds this subject (`ChainCell`).
    pub(super) cells: Vec<ChainCell>,
}

impl Table {
    /// Retires what read `subject`, and empties its record, so a subject given out again starts
    /// with no readers. The layout holders are not taken here: `Table::retire` takes them first.
    pub(super) fn drain(&mut self, subject: u32) {
        let Some(record) = self.subjects.get_mut(subject as usize) else {
            return;
        };
        let SubjectReaders {
            proofs,
            inherited,
            facts,
            cells,
        } = std::mem::take(record);
        retire_each(cells);
        if let Some(store) = self.fact_store {
            facts.into_iter().for_each(|entry| store.clear(entry));
        }
        for entry in inherited {
            if let Some(cache) = self.inherited.get_mut(entry as usize) {
                cache.proved = false;
            }
        }
        for kind in PROOF_KINDS {
            if proofs & (1 << kind as u32) != 0 {
                self.retire_kind(kind);
            }
        }
    }

    /// Lists `cell` as reading `subject`, first dropping the list's retired cells where it
    /// reaches a power of two past `CELL_READERS_PRUNE`, amortized over the pushes that grew it.
    pub(super) fn push_cell_reader(&mut self, subject: u32, cell: ChainCell) {
        let cells = &mut self.subjects[subject as usize].cells;
        if cells.len() >= CELL_READERS_PRUNE && cells.len().is_power_of_two() {
            cells.retain(|cell| cell.holds());
        }
        cells.push(cell);
    }
}

/// Retires each of `cells`, which the retirement has taken out of its list.
pub(super) fn retire_each(cells: impl IntoIterator<Item = ChainCell>) {
    cells.into_iter().for_each(|cell| {
        cell.retire();
    });
}

/// Lists `entry` in a subject's `list` of readers, and deduplicates the list once it holds more
/// than `bound` entries. An entry proved again without its subject changing is listed again, so
/// the deduplication is amortized over the pushes that grew the list.
pub(super) fn push_reader(list: &mut Vec<u32>, entry: u32, bound: usize) {
    list.push(entry);
    if list.len() > bound {
        list.sort_unstable();
        list.dedup();
    }
}
