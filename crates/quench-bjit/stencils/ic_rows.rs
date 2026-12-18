//! A property read uses the shape observed at one inline-cache entry.
//! Reads and stores share the staged cache operations and chain continuations.
//! Store bindings live in `ic_store_rows.rs`.
//!
//! A get takes its destination in hole 0 and its receiver in hole 4. A fourth fact
//! moves the receiver into the upper half of hole 0. Hole 1 holds the
//! upper-word table for decoding packed references. The receiver shape is hole 2.
//! A layout-guarded read takes the id in hole 2 and its displacement in hole 3.
//! A shape-guarded own read takes the wide and packed byte offsets in holes 3 and 4. A prototype
//! read takes the holder shape and its wide offset there instead.
//! The stitcher supplies these operands from the site's cache record.
//!
//! Outcomes. A hit continues at `HOLE_NEXT`, or at `HOLE_TAKEN` where the row is `CHAINED`: the
//! stitcher points it past the rest of the site's chain. A miss of a `CHAINED` row falls to
//! `HOLE_NEXT`, the site's next entry; the last entry's miss, and a destination that cannot hold
//! the value, leave through exit 0 with nothing written, so the interpreter runs the
//! instruction. Receiver proofs (a direct object, the record table present) are per-execution
//! facts, proved once per row.
//!
//! A dynamic own read checks the shape and supported forms together. The inline
//! bit selects the load. Each load uses the displacement derived from the same slot
//! by `SlotOffsets::of`. Any future re-patching must update the shape and both
//! displacements together under the corresponding shape dependencies.

use quench_edge::ShapeId;
use crate::codes::{IC_GET_HOLDER_ROW, IC_GET_PACKED_ROW, IC_GET_ROW, MEM};
use crate::ic_chain::{ENTRY_HOLES, finish_chained, packed_site_object};
use crate::stage::StencilStage;
use crate::places::{Places, deliver};
use crate::places_property::{planned_read, site_object};
use crate::staged::{Step, ic::IcOp, object::Form};
use crate::typed_ir::Rep;
use crate::words::{Out, S, payload};

/// The holder's read of the receiver's prototype slot, as the planned frame's ops name it (`IC_GET_HOLDER_ROW`).
#[inline(always)]
fn holder_read(stage: &mut StencilStage, places: Places, receiver: u64) -> (Step<u64, ()>, S) {
    let ops = [
        IcOp::GuardShape(ShapeId::from_raw(0)),
        IcOp::Prototype,
        IcOp::GuardShape(ShapeId::from_raw(0)),
        IcOp::LoadPrototypeSlot(0),
    ];
    planned_read(stage, places, receiver, ops)
}

/// The own slot's read of the receiver, as the planned frame's ops name it (`IC_GET_ROW`).
#[inline(always)]
fn own_read(stage: &mut StencilStage, places: Places, receiver: u64) -> (Step<u64, ()>, S) {
    let ops = [
        IcOp::GuardShape(ShapeId::from_raw(0)),
        IcOp::LoadSlot {
            slot: 0,
            form: Form::Either,
            storage_len: 1,
            rep: Rep::Tagged,
        },
    ];
    planned_read(stage, places, receiver, ops)
}

/// Project the receiver's own or prototype read into destination `D`.
#[inline(always)]
pub(crate) fn run<const KIND: u8, const CHAINED: bool, const D: u8>(s: S) -> Out {
    let payload = payload(&s);
    let mut stage = StencilStage::with_payload(ENTRY_HOLES, payload as u64);
    let places = Places::new::<D, MEM, MEM>(s);
    let (step, s) = match KIND {
        IC_GET_HOLDER_ROW => holder_read(&mut stage, places, packed_site_object(&s)),
        IC_GET_ROW => own_read(&mut stage, places, packed_site_object(&s)),
        _ => {
            let form = if KIND == IC_GET_PACKED_ROW { Form::Packed } else { Form::Arena };
            let plan = crate::staged::property::OwnRead::for_form(
                quench_edge::LayoutId::from_raw(0), 0, form,
            );
            planned_read(&mut stage, places, site_object(&s), plan)
        }
    };
    finish_chained::<CHAINED, _>(s, step, |s, word| deliver::<D>(s, word))
}
