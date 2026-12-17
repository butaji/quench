//! Jump and poll rows and their frame hooks share one shard dependency.

use super::*;
use crate::staged::back_edge;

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

    /// Hole 1 binds the activation's budget directly.
    #[inline(always)]
    pub(crate) fn spend_budget(&self) -> Option<()> {
        use crate::layout::record_heads::BackedgeBudget;
        let budget = (self.s.ctx + hole::<1>()) as *mut BackedgeBudget;
        // SAFETY: poll_holes names the aligned field of this live call
        // context. Only this activation spends it, before any callout.
        unsafe { (*budget).spend() }
    }
}

/// The kind selects a poll, a poll with a budget debit, or no guard.
/// Only a successful guard reaches the jump or fallthrough.
#[inline(always)]
pub(super) fn control_row<const K: u8>(mut frame: Places) -> Out {
    let mut stage = Concrete::from_hole(0);
    let proceed = match K {
        JUMP => Some(()),
        JUMP_POLL | POLL_COUNT => back_edge(&mut stage, &mut frame, ()),
        JUMP_WATCH | POLL => frame.safepoint(&mut stage, ()),
        _ => unreachable!(),
    };
    if proceed.is_none() {
        return Out::Exit(frame.s);
    }
    if const { matches!(K, POLL | POLL_COUNT) } {
        return Out::Next(frame.s);
    }
    frame.jump(&mut stage);
    Out::Taken(frame.s)
}
