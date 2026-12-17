//! The inline-cache rows of a planned site: the fast row a site's inline cache takes, the proof a typed
//! object read delivers, and the receiver's word. Planning only (`plan::heap_plan`).

use super::*;
use crate::compiled::Refusal;

/// A site read's or store's run with its inline-cache row (`Decoded::ic`) ahead of it: the row's
/// hit, the shape it holds, continues at the next instruction; a miss, or a destination that
/// cannot hold the word, falls to the site row behind it, which the entry tables answer, and then
/// to the proof that the receiver is a direct object (`proofs`), which the receiver stays while its register
/// holds it. A receiver every path proved takes the row that only compares its shape (`Decoded::proven`).
pub(super) fn ic_plan(
    decoded: &Decoded,
    homes: &Homes,
    heap: Heap,
    pc: u32,
    [(dst, dst_hole), (a, a_hole)]: [(Place, u64); 2],
    mut site: Planned,
) -> Result<Planned, Refusal> {
    let Some(_) = decoded
        .ic
        .filter(|_| matches!(heap, Heap::Site | Heap::SiteStore))
    else {
        return Ok(site);
    };
    let receiver = receiver_word(decoded, homes, heap, a_hole);
    let proof = proofs::surviving_receiver(decoded).is_some()
        .then(|| proof_row(receiver, pc))
        .transpose()?;
    if !decoded.takes_ic_row() {
        // No inline-cache row: the site row runs, then the proof, which holds the receiver's shape for the rows after it.
        if let Some(proof) = proof {
            site.node = None;
            site.post.push(proof);
        }
        return Ok(site);
    }
    let delivered = typed_object_proof(decoded, heap, dst_hole, pc)?;
    let fast = ic_fast_run(decoded, homes, heap, pc, [(dst, dst_hole), (a, a_hole)])?;
    site.post.extend(proof);
    site.post.extend(delivered);
    Ok(super::steps::behind(fast, site))
}

/// The frame word of an inline-cache site's receiver: its operand's hole for a get, its base's home for a set.
pub(super) fn receiver_word(decoded: &Decoded, homes: &Homes, heap: Heap, a_hole: u64) -> u64 {
    if heap == Heap::Site {
        a_hole
    } else {
        decoded.base.map_or(0, |register| {
            homes.offset(register)
        })
    }
}

/// The proof a typed object read's destination takes on the site row's path as well (`proofs::typed_object`):
/// the fast row delivers a word the slot's dependency holds to be a direct object, but the site row delivers any
/// word, so the proof leaves unless it is one. The destination is a frame slot (`repr::keep_typed_reads`).
pub(super) fn typed_object_proof(
    decoded: &Decoded,
    heap: Heap,
    dst_hole: u64,
    pc: u32,
) -> Result<Option<Planned>, Refusal> {
    (heap == Heap::Site
        && decoded.typed.is_some_and(|dependency| {
            dependency.ty == quench_runtime::typed_ir::Type::DIRECT_OBJECT_FAMILY
        }))
    .then(|| proof_row(dst_hole, pc))
    .transpose()
}

/// The inline-cache row of a site's fast arm, which hops past the site row when it hits.
pub(super) fn ic_fast_run(
    decoded: &Decoded,
    homes: &Homes,
    heap: Heap,
    pc: u32,
    [(dst, dst_hole), (a, a_hole)]: [(Place, u64); 2],
) -> Result<Planned, Refusal> {
    let ic = ic_heap(decoded, heap);
    let row = HeapRow {
        heap: ic,
        dst,
        a,
        b: Place::Mem,
        entry: !untested_get(decoded, ic, dst),
    };
    let holes = heap_holes(decoded, homes, ic, false, [dst_hole, a_hole, 0]);
    let mut fast = Planned::single(base_rows::stencil(row)?, holes, Some(pc + 1), None);
    fast.exits = vec![HoleKind::Ahead(1)];
    Ok(fast)
}

/// The inline-cache row a site's heap row takes (`Heap::IcGet` and the other `Ic` rows), by whether the site is a get or a set,
/// its shape is proven, its slot is flat, and whether its slot holds an int32.
pub(super) fn ic_heap(decoded: &Decoded, heap: Heap) -> Heap {
    let int = decoded
        .slot
        .is_some_and(|ty| ty.is_subtype(quench_runtime::typed_ir::Type::INT32));
    match (heap, decoded.proven, decoded.flat) {
        (Heap::Site, false, _) => Heap::IcGet(decoded.formed.map_or(
            quench_runtime::staged::Form::Either,
            quench_runtime::staged::ic::form_of_layout,
        )),
        (Heap::Site, true, false) => Heap::IcKnownGet,
        (Heap::Site, true, true) => Heap::IcKnownGetFlat,
        (_, false, _) => Heap::IcSet { int },
        (_, true, false) => Heap::IcKnownSet {
            int,
            admitted: decoded.admitted,
        },
        (_, true, true) => Heap::IcKnownSetFlat {
            int,
            admitted: decoded.admitted,
        },
    }
}

/// Whether a known get of `ic` into `dst` takes the row variant that delivers to its pinned double untested (its entry flag
/// cleared): a get whose slot the fact store proved a Number (`Decoded::typed`, kept by `repr::keep_typed_reads`). An object
/// slot has no such variant: its destination is a direct object by the dependency alone (`proofs::typed_object`).
pub(super) fn untested_get(decoded: &Decoded, ic: Heap, dst: Place) -> bool {
    ic == Heap::IcKnownGet
        && decoded.typed.is_some_and(|dependency| {
            dependency
                .ty
                .is_subtype(quench_runtime::typed_ir::Type::NUMBER)
        })
        && matches!(dst, Place::PinF(_))
}
