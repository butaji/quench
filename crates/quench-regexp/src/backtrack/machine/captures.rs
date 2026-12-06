//! The instructions that record captures: opening, closing and resetting them.
use super::*;

/// Records where `count` groups open, keeping the old values on the stack when backtracking
/// must undo them.
#[inline(always)]
pub fn capture_open<M: Machine>(
    machine: &mut M,
    (temporary, count, restores): (u32, u32, bool),
    at: At<M>,
) -> Next<M> {
    for register in temporary..temporary + count {
        if restores {
            set(machine, register, at.position)
        } else {
            machine.store(register, at.position)
        }
    }
    Step::Continue(at.next())
}

#[inline(always)]
pub fn capture_close<M: Machine>(
    machine: &mut M,
    (capture, temporary): (u32, u32),
    at: At<M>,
) -> Next<M> {
    let start = machine.load(temporary);
    set_capture(machine, capture, (start, at.position));
    Step::Continue(at.next())
}

/// Unsets the captures listed in `Program::lists[first..first + count]`.
#[inline(always)]
pub fn reset_captures<M: Machine>(
    machine: &mut M,
    (first, count): (u32, u32),
    at: At<M>,
) -> Next<M> {
    for index in first..first + count {
        let capture = machine.listed(index);
        reset_capture(machine, capture);
    }
    Step::Continue(at.next())
}

/// Unsets `capture` where it is set (`Inst::ResetCaptures`, one listed capture).
#[inline(always)]
fn reset_capture<M: Machine>(machine: &mut M, capture: u32) {
    let (current, unset) = (machine.load(start_register(capture)), machine.unset());
    let same = machine.equal(current, unset);
    let is_set = machine.not(same);
    machine.when(is_set, |machine| {
        set_capture(machine, capture, (unset, unset))
    });
}
