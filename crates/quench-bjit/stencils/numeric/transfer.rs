//! Register transfers and slot initialization.

use super::*;
use crate::staged::stencil_rows::step_move_of;

/// A move or a spill: the first operand into the destination, converted to its representation.
#[inline(always)]
pub(super) fn copy_row(mut frame: Places) -> Out {
    let copied = step_move_of::<op_kind::kind_types::Move_, _, _>(
        &mut Concrete::from_hole(0),
        &mut frame,
        DEST,
        LEFT,
    );
    finish(frame, matches!(copied, Step::Value(_)))
}

/// The tag of a fresh int slot: the upper half of its word. No staged operation writes a slot's
/// tag half alone; the stencil's own representation write.
#[inline(always)]
pub(super) fn tag_init(frame: Places) -> Out {
    let s = frame.s;
    // SAFETY: the frame slot of hole 0 is writable; the stencil writes its tag half only.
    unsafe { (slot::<0>(&s).wrapping_add(HIGH_HALF_AT) as *mut u32).write(INT_HIGH as u32) };
    Out::Next(s)
}
