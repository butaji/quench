//! The operand holes of a heap row: the frame and entry-record words a row reads and writes, derived from the decoded
//! row's places and its variant (`heap_holes`, `site_holes`, `slot_holes`).

use super::*;
use quench_runtime::staged::Form;

/// Whether a heap row is the variant its decode's `hole` selects: an array the entry record holds
/// is named by its record offset, else by its slot; a site read is a chain of two reads, a
/// folded read of the receiver stands on the receiver. A store's variant is its gate (`Decoded::gated`).
pub(super) fn heap_variant(heap: Heap, hole: u64) -> bool {
    match heap {
        Heap::Store | Heap::Index | Heap::TypedStore(_) | Heap::TypedIndex(_) => hole != 0,
        Heap::TypedLength => true,
        Heap::SiteChain | Heap::ThisChain | Heap::ThisHeld => true,
        _ => false,
    }
}

/// The hole values of the rows that read or store through a field cache entry, read a folded
/// prototype-held field, or take the receiver: `None` for any other row. `base` is the frame offset of
/// the object register a store writes through.
pub(super) fn site_holes(
    decoded: &Decoded,
    heap: Heap,
    base: u64,
    [dst_hole, a_hole, _]: [u64; 3],
) -> Option<[u64; HOLES]> {
    let upper = quench_runtime::value::narrow_upper_words() as u64;
    let folded = decoded.folded.map_or(0, Folded::word);
    let frame = ReadFrame { dst: dst_hole, receiver: a_hole };
    Some(padded_holes(match heap {
        Heap::SiteStore => [base, a_hole, decoded.hole, decoded.admitted_tags(), 0],
        Heap::ThisStore => [0, a_hole, decoded.hole, decoded.admitted_tags(), 0],
        Heap::ThisSite | Heap::ThisChain => [dst_hole, upper, decoded.hole, 0, 0],
        Heap::Site | Heap::SiteChain => frame.bind([upper, decoded.hole]),
        Heap::Held => frame.bind([folded, decoded.hole]),
        Heap::ThisHeld => [dst_hole, folded, decoded.hole, 0, 0],
        _ => ic_site_holes(decoded, heap, [base, a_hole, dst_hole, upper])?,
    }))
}

/// The holes of an inline-cache site row (`Heap::IcGet` and the other `Ic` rows): the receiver and offset holes, the
/// atom and the cache entry's words, as the row reads them. `holes` is `[base, a_hole, dst_hole, upper]`.
pub(super) fn ic_site_holes(
    decoded: &Decoded,
    heap: Heap,
    [base, a_hole, dst_hole, upper]: [u64; 4],
) -> Option<[u64; HOLES]> {
    let ic = decoded.ic?;
    let frame = ReadFrame { dst: dst_hole, receiver: a_hole };
    Some(match heap {
        Heap::IcGet(Form::Either) | Heap::IcKnownGet => frame.bind(ic.read_operands(upper)),
        Heap::IcGet(form) => {
            let layout = decoded.formed?;
            let offsets = quench_runtime::staged::object::SlotOffsets::of(ic.slot);
            let offset = if form == Form::Packed { offsets.packed } else { offsets.wide };
            frame.bind([upper, u64::from(layout.raw()), offset])
        }
        Heap::IcSet { .. }
        | Heap::IcKnownSet {
            admitted: false, ..
        } => [
            base,
            a_hole,
            u64::from(decoded.atom.unwrap_or_default().raw()),
            u64::from(ic.shape),
            ic.flat_offset(),
        ],
        // An admitted store takes no atom test, so its shape is hole 2 (`slot_store::proved_known_store`) and the offset hole 3.
        Heap::IcKnownSet { admitted: true, .. } => {
            [base, a_hole, u64::from(ic.shape), ic.flat_offset(), 0]
        }
        _ => return flat_ic_site_holes(decoded, heap, [base, a_hole, dst_hole, upper]),
    })
}

/// The holes of a flat inline-cache row (`Heap::IcKnownGetFlat` and `Heap::IcKnownSetFlat`). The flat rows
/// read no shape: the offset follows the atom where the store tests it (`IcKnownSetFlat`), else leads.
pub(super) fn flat_ic_site_holes(
    decoded: &Decoded,
    heap: Heap,
    [base, a_hole, dst_hole, upper]: [u64; 4],
) -> Option<[u64; HOLES]> {
    let ic = decoded.ic?;
    let frame = ReadFrame { dst: dst_hole, receiver: a_hole };
    Some(match heap {
        Heap::IcKnownGetFlat => frame.bind([upper, 0, ic.flat_offset()]),
        Heap::IcKnownSetFlat {
            admitted: false, ..
        } => [
            base,
            a_hole,
            u64::from(decoded.atom.unwrap_or_default().raw()),
            ic.flat_offset(),
            0,
        ],
        Heap::IcKnownSetFlat { admitted: true, .. } => [base, a_hole, ic.flat_offset(), 0, 0],
        _ => return None,
    })
}

/// The hole values of a heap row of `decoded`, given its holes of destination, first and second operand.
pub fn heap_holes(
    decoded: &Decoded,
    homes: &Homes,
    heap: Heap,
    entry: bool,
    holes @ [dst_hole, a_hole, b_hole]: [u64; 3],
) -> [u64; HOLES] {
    let base = if entry {
        decoded.hole
    } else {
        decoded.base.map_or(0, |register| {
            homes.offset(register)
        })
    };
    site_holes(decoded, heap, base, holes)
        .or_else(|| global_holes(decoded, heap, holes))
        .or_else(|| slot_holes(heap, dst_hole, a_hole))
        .or_else(|| test_holes(decoded, heap, dst_hole, a_hole))
        .unwrap_or_else(|| fallback_holes(decoded, heap, base, entry, dst_hole, a_hole, b_hole))
}

/// The holes of a heap row that tests a value: its type, identity or liveness.
pub(super) fn test_holes(
    decoded: &Decoded,
    heap: Heap,
    dst_hole: u64,
    a_hole: u64,
) -> Option<[u64; HOLES]> {
    Some(padded_holes(match heap {
        Heap::TypeofIs { index, .. } => [dst_hole, a_hole, u64::from(index)],
        Heap::Identity => [0, a_hole, decoded.hole],
        Heap::TypeofString => [dst_hole, a_hole, decoded.hole],
        _ => return None,
    }))
}

/// The holes of a heap row addressed by a frame or environment slot.
pub(super) fn slot_holes(heap: Heap, dst_hole: u64, a_hole: u64) -> Option<[u64; HOLES]> {
    Some(padded_holes(match heap {
        Heap::Capture(slot) | Heap::EnvLocal(slot) => {
            [dst_hole, u64::from(slot), u64::from(slot) * SLOT]
        }
        Heap::LoadLocal(slot) | Heap::LoadChecked(slot) => [dst_hole, u64::from(slot), 0],
        Heap::StoreLocal(slot) | Heap::StoreChecked(slot) => [0, a_hole, u64::from(slot)],
        Heap::CaptureSet(slot) | Heap::EnvStore(slot) | Heap::EnvDefine(slot) => {
            [a_hole, u64::from(slot), u64::from(slot) * SLOT]
        }
        _ => return None,
    }))
}
