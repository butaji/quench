//! Bind the ordinary entry view to an invariant environment slot. Inspect
//! the final stitched program so an inlined call contributes its own effects.
use super::*;
use crate::compiled::LoopEntry;

/// Only reads and control flow may continue with a borrowed backing. A guard
/// miss leaves this activation. In particular, a generic string add can run
/// guest conversion even though it looks like a numeric row.
fn preserves(row: &Decoded, kinds: Option<&OperandKinds>) -> bool {
    matches!(
        row.step,
        None | Some(Step::Guard(Heap::EnvLocal(_)) | Step::Leave)
    ) && matches!(
        row.heap,
        None | Some(Heap::Capture(_) | Heap::Site | Heap::Index | Heap::Length | Heap::Identity)
    ) && !concat_site(row, kinds)
}

/// Only the adjacent definition can supply the array. Exclude jump targets
/// and suppress resume stubs at the dependent read, where the frame could
/// otherwise hold a different value. The tile planner can omit the
/// write only if the receiver dies and a miss replays the producer.
pub(super) fn plan(
    ending: Ending,
    origins: &[Origin],
    rows: &mut Rows,
    relies: &mut BitSet,
) -> Box<[u16]> {
    if ending != Ending::Region
        || !rows
            .decoded
            .iter()
            .any(|r| r.heap == Some(Heap::Index) && r.hole == 0)
    {
        return Box::default();
    }
    let mut targets = BitSet::new(rows.decoded.len());
    for (i, row) in rows.decoded.iter().enumerate() {
        if !rows.reached.contains(i) {
            continue;
        }
        if !preserves(row, rows.kinds[i].as_ref()) {
            return Box::default();
        }
        if let Some(target) = row.target {
            targets.checked_insert(target as usize);
        }
    }
    // Only index operations create a demand for a backing. A length
    // query can precede its first index and reuse the same proof.
    let mut slots = Vec::new();
    for i in 1..rows.decoded.len() {
        if rows.decoded[i].heap == Some(Heap::Index)
            && let Some(slot) = source_slot(rows, origins, &targets, i)
            && !slots.contains(&slot)
            && LoopEntry::view_words(slots.len()).is_some()
        {
            slots.push(slot);
        }
    }
    if !slots.is_empty() {
        project(rows, origins, &targets, relies, &slots);
    }
    slots.into_boxed_slice()
}

/// The immediately preceding row must be the sole definition on every
/// path. The caller excludes resume at the consumer through `relies`.
fn source_slot(rows: &Rows, origins: &[Origin], targets: &BitSet, i: usize) -> Option<u16> {
    let producer = &rows.decoded[i - 1];
    let (Some(Step::Guard(Heap::EnvLocal(slot))), Some(dst)) = (producer.step, producer.dst) else {
        return None;
    };
    let read = &rows.decoded[i];
    (read.hole == 0
        && matches!(read.a, Some(Source::Register(base)) if base == dst)
        && matches!(origins[i - 1..=i], [Origin::Caller(_), Origin::Caller(_)])
        && !targets.contains(i)
        && rows.reached.contains(i)
        && rows.reached.contains(i - 1))
    .then_some(slot)
}

/// Reuse ordinary entry fields for both tagged results. Plan the base
/// write so that a later exit observes the same register file.
fn project(
    rows: &mut Rows,
    origins: &[Origin],
    targets: &BitSet,
    relies: &mut BitSet,
    slots: &[u16],
) {
    for i in 1..rows.decoded.len() {
        let Some(heap @ (Heap::Index | Heap::Length)) = rows.decoded[i].heap else {
            continue;
        };
        let Some(slot) = source_slot(rows, origins, targets, i) else {
            continue;
        };
        let Some(words) = slots
            .iter()
            .position(|s| *s == slot)
            .and_then(LoopEntry::view_words)
        else {
            continue;
        };
        field(&mut rows.decoded[i - 1], words.base);
        if heap == Heap::Length {
            field(&mut rows.decoded[i], words.length);
        } else {
            rows.decoded[i].hole = (words.values * size_of::<u64>()) as u64;
        }
        relies.insert(i);
    }
}

fn field(row: &mut Decoded, word: usize) {
    row.step = None;
    row.heap = Some(Heap::Field);
    row.a = None;
    row.hole = (word * size_of::<u64>()) as u64;
}
