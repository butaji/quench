//! The type-erased compile a core record holds until it installs: a loop region's.

use super::*;

/// The loop region compile a core record holds type-erased (`LoopPending`, the work of a loop's memo).
#[inline]
pub fn pending_osr(pending: Box<dyn std::any::Any>) -> Box<PendingOsrRegion> {
    pending
        .downcast()
        .unwrap_or_else(|_| unreachable!("a loop region compile is a `PendingOsrRegion`"))
}

/// `pending_osr`, borrowed.
#[inline]
pub fn pending_osr_ref(pending: &dyn std::any::Any) -> &PendingOsrRegion {
    pending
        .downcast_ref()
        .unwrap_or_else(|| unreachable!("a loop region compile is a `PendingOsrRegion`"))
}
