//! Lane resumption: the resumed-state enum, and the accumulator positions a handler resumes with.

use super::*;

/// Where the lane continues once an activation completes (`complete_activation_in_lane`): after
/// the call in its caller, with these registers and view, or out of the lane at a frame's
/// call record that returns the completion (`frame_return`).
pub(super) enum Resumed {
    At(Registers, Ip, Carried),
    /// The handler's result as it is: an `exit`, or a record the lane dispatches next from its
    /// context's state (a handler a raise entered, `unwound_in_place`).
    Exit(Ip),
}

impl Resumed {
    /// The resumption an activation's result makes: its registers and first record continue with
    /// `view`, or its exit leaves the lane there.
    pub(super) fn of_activation(activated: Result<(Registers, Ip), Ip>, view: Carried) -> Self {
        match activated {
            Ok((registers, next)) => Resumed::At(registers, next, view),
            Err(next) => Resumed::Exit(next),
        }
    }

    /// The record the lane loop continues at for this resumption, which it dispatches with
    /// the context's registers and view, as a build without sibling calls continues every
    /// record (`next!`): for a helper whose own result is the lane loop's.
    pub(super) fn into_loop(self) -> Ip {
        match self {
            Resumed::At(_, next, _) | Resumed::Exit(next) => next,
        }
    }
}

/// Which field of a record reads the accumulator: none, or the field the
/// constant names. The view selects a reading instantiation only where the
/// field's register is the previous record's result register and control
/// reaches the record only by falling through from it.
pub(super) const ACC_NONE: u8 = 0;

/// `LaneView::accumulator_registers` of a record that reads no accumulator.
pub(crate) const NO_ACCUMULATOR: u16 = u16::MAX;

/// The first register of the immediate's register pair: a select's
/// condition.
pub(super) const ACC_PAIR: u8 = 4;

/// Accumulator positions a record may read: none, A, B, C and the pair.
pub(crate) const ACC_POSITIONS: usize = 5;
