//! The reader records of the watched subjects: what read each subject, and what a change to it
//! retires. One record per subject, so a retirement reads one record rather than one list per
//! kind of reader (`Table::drain`).
use super::*;

/// The byte size of a subject's record: a bitset word, padding, one `Vec` header. Pinned so a
/// new column that grows the per-subject cost is a visible decision.
const SUBJECT_READERS_BYTES: usize = 32;
const _: () = assert!(std::mem::size_of::<SubjectReaders>() == SUBJECT_READERS_BYTES);

/// What read one watched subject, by kind of reader. Each column keeps its cheapest encoding:
/// proof kinds as a bitset (idempotent, so it cannot grow), and fact entries as 4-byte indexes.
#[derive(Default)]
pub(super) struct SubjectReaders {
    /// The kinds of the proofs that read this subject, as bits (`ProofKind`).
    pub(super) proofs: u32,
    /// The fact-table entries (`FactStore`) whose answer read this subject.
    pub(super) facts: Vec<u32>,
}

impl Table {
    /// Retires what read `subject`, and empties its record, so a subject given out again starts
    /// with no readers. The layout holders are not taken here: `Table::retire` takes them first.
    pub(super) fn drain(&mut self, subject: u32) {
        let Some(record) = self.subjects.get_mut(subject as usize) else {
            return;
        };
        let SubjectReaders { proofs, facts } = std::mem::take(record);
        if let Some(store) = self.fact_store {
            facts.into_iter().for_each(|entry| store.clear(entry));
        }
        for kind in PROOF_KINDS {
            if proofs & (1 << kind as u32) != 0 {
                self.retire_kind(kind);
            }
        }
    }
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
