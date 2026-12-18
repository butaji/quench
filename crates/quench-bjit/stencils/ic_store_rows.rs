//! Inline-cache stores take the receiver offset, value, atom, shape and wide
//! offset in that order. Reads and stores share the chain continuations.

use crate::codes::MEM;
use crate::ic_chain::{ENTRY_HOLES, finish_chained};
use crate::places::{DEST, LEFT, Places};
use crate::places_property::{Callout, planned_frame};
use crate::stage::StencilStage;
use crate::staged::stencil_rows::step_field_set_of;
use crate::words::{Out, S, payload};

/// Store the value (`A`, hole 1) into the receiver (hole 0) through the entry's
/// flat own slot past the store gate (`FlatStore`). An int32 row takes int32 values only, so no
/// compiled read of the slot's type is widened.
#[inline(always)]
pub(crate) fn run<const INT: bool, const CHAINED: bool, const A: u8>(s: S) -> Out {
    let payload = payload(&s);
    let mut stage = StencilStage::with_payload(ENTRY_HOLES, payload as u64);
    let mut frame = planned_frame(Places::new::<MEM, A, MEM>(s), [], Callout::FlatStore { int: INT });
    let step = step_field_set_of(
        &mut stage,
        &mut frame,
        LEFT,
        Some(DEST),
    );
    finish_chained::<CHAINED, _>(frame.s, step, |s, _| Out::Next(s))
}
