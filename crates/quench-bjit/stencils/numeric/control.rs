//! Jump and poll rows and their frame hooks share one shard dependency.

use super::*;
use crate::staged::stencil_rows::{step_back_edge_of, step_jump_of, step_safepoint_of};

impl<V: crate::places::View> Places<V> {
    /// Continue while no interrupt is pending: the staged `gated_poll` row over the process-wide attention
    /// byte (hole 3, an absolute word the planner patches with `execution_interrupt::attention_address`)
    /// and the run's own byte (the context's pointer at hole 0). The frame's `safepoint` answers it for
    /// the staged safepoint row.
    #[inline(always)]
    pub(crate) fn poll_interrupt(&self) -> Option<()> {
        crate::staged::poll::gated_poll(
            &mut Concrete::<crate::staged::Arenas>::from_hole(0),
            hole64::<HOLE_FOURTH>(),
            (self.s.ctx + hole::<0>()) as u64,
            (),
        )
    }

    /// A taken backward edge spends one of the run's budget: word 0 of the loop entry record, primed with the budget and
    /// debited here (the lane's flush subtracts its trips the same way). Holes 1 and 2 are the offsets of the context's
    /// payload pointer and of the entry pointer in the payload (`BackEdge`, after its poll). None once the budget is
    /// spent: the edge then leaves through the row's exit, the jump not taken.
    #[inline(always)]
    pub(crate) fn spend_budget(&self) -> Option<()> {
        // SAFETY: the payload and entry pointers the holes name are the activation's live records.
        unsafe {
            let payload = ((self.s.ctx + hole::<1>()) as *const usize).read();
            let entry = ((payload + hole::<HOLE_B>()) as *const usize).read();
            let left = (entry as *const i64).read().wrapping_sub(1);
            (entry as *mut i64).write(left);
            (left >= 0).then_some(())
        }
    }
}

/// The staged safepoint over the row's places: whether the row may continue.
#[inline(always)]
fn poll_step(frame: &mut Places) -> bool {
    matches!(
        step_safepoint_of::<op_kind::kind_types::Safepoint_, _, _>(&mut Concrete::from_hole(0), frame, ()),
        Step::Value(_)
    )
}

/// The staged back edge over the row's places: polls the interrupt flag, then counts the taken edge.
#[inline(always)]
fn back_edge_step(frame: &mut Places) -> bool {
    matches!(
        step_back_edge_of::<op_kind::kind_types::BackEdge_, _, _>(&mut Concrete::from_hole(0), frame, ()),
        Step::Value(_)
    )
}

/// The kind selects a poll, a poll with a budget debit, or no guard.
/// Only a successful guard reaches the jump or fallthrough.
#[inline(always)]
pub(super) fn control_row<const K: u8>(mut frame: Places) -> Out {
    let proceed = match K {
        JUMP => true,
        JUMP_POLL | POLL_COUNT => back_edge_step(&mut frame),
        JUMP_WATCH | POLL => poll_step(&mut frame),
        _ => unreachable!(),
    };
    if !proceed {
        return Out::Exit(frame.s);
    }
    if const { matches!(K, POLL | POLL_COUNT) } {
        return Out::Next(frame.s);
    }
    match step_jump_of::<op_kind::kind_types::Jump_, _, _>(&mut Concrete::from_hole(0), &mut frame) {
        Step::Control(()) => Out::Taken(frame.s),
        _ => Out::Exit(frame.s),
    }
}
