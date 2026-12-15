//! The frame answers the tier guards read (`staged/guard.rs`): the active realm's globals word, read from the
//! row's holes. `places.rs` answers `Frame`'s `realm_globals` hook with it.

use crate::heap_rows::{payload, word_at};
use crate::layout::JS_STEP_VM;
use crate::numeric::{HOLE_A, HOLE_B, S};
use crate::words::hole;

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
