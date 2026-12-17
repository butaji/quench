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
/// otherwise hold a different value. The producing row remains observable.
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
    let mut slots = Vec::new();
    for i in 1..rows.decoded.len() {
        let producer = &rows.decoded[i - 1];
        let (Some(Step::Guard(Heap::EnvLocal(slot))), Some(dst)) = (producer.step, producer.dst)
        else {
            continue;
        };
        let read = &rows.decoded[i];
        if read.heap != Some(Heap::Index)
            || read.hole != 0
            || !matches!(read.a, Some(Source::Register(base)) if base == dst)
            || !matches!(origins[i - 1..=i], [Origin::Caller(_), Origin::Caller(_)])
            || targets.contains(i)
            || !rows.reached.contains(i)
            || !rows.reached.contains(i - 1)
        {
            continue;
        }
        let index = slots.iter().position(|s| *s == slot).unwrap_or(slots.len());
        let Some(word) = LoopEntry::view_word(index) else {
            break;
        };
        if index == slots.len() {
            slots.push(slot);
        }
        rows.decoded[i].hole = (word * size_of::<u64>()) as u64;
        relies.insert(i);
    }
    slots.into_boxed_slice()
}
