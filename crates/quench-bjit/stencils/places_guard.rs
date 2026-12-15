//! The frame answers the tier guards read (`staged/guard.rs`): the code's invalidation word and the
//! active realm's globals word, each read from the row's holes. `places.rs` answers `Frame`'s
//! `invalidation` and `realm_globals` hooks with these.

use crate::layout::JS_STEP_VM;
use crate::staged::Concrete;
use crate::words::{HOLE_A, HOLE_B, HOLE_FOURTH, S, hole, hole64, payload, word_at};

/// Whether an interrupt was requested: the staged `gated_poll` row over the process-wide attention
/// byte (hole 3, an absolute word the planner patches with `execution_interrupt::attention_address`)
/// and the run's own byte (the context's pointer at hole 0). The frame's `safepoint` answers it for
/// the staged safepoint row.
#[inline(always)]
pub(crate) fn interrupted(s: &S) -> bool {
    crate::staged::poll::gated_poll(
        &mut Concrete::<crate::staged::Arenas>::from_hole(0),
        hole64::<HOLE_FOURTH>(),
        (s.ctx + hole::<0>()) as u64,
        (),
    )
    .is_none()
}

/// The code's invalidation word: the word at the address in hole 1 (`LIVE_ROW`).
#[inline(always)]
pub(crate) fn invalidation(s: &S) -> u64 {
    word_at(hole64::<HOLE_A>() as usize, 0)
}

/// The active realm's global object word: the word at hole 1's byte offset in the VM the payload names
/// (`REALM_ROW`).
#[inline(always)]
pub(crate) fn realm_globals(s: &S) -> u64 {
    word_at(word_at(payload(s), JS_STEP_VM) as usize, hole::<HOLE_A>())
}

/// A taken backward edge spends one of the run's budget: word 0 of the loop entry record, primed with the budget and
/// debited here (the lane's flush subtracts its trips the same way). Holes 1 and 2 are the offsets of the context's
/// payload pointer and of the entry pointer in the payload (`BackEdge`, after its poll). False once the budget is
/// spent: the edge then leaves through the row's exit, the jump not taken.
#[inline(always)]
pub(crate) fn count_edge(s: &S) -> bool {
    // SAFETY: the payload and entry pointers the holes name are the activation's live records.
    unsafe {
        let payload = ((s.ctx + hole::<1>()) as *const usize).read();
        let entry = ((payload + hole::<HOLE_B>()) as *const usize).read();
        let left = (entry as *const i64).read().wrapping_sub(1);
        (entry as *mut i64).write(left);
        left >= 0
    }
}
